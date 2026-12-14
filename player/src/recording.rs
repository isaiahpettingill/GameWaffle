use crate::{Error, fit_frame};
use sdl3::{
    pixels::{Color, PixelFormat},
    rect::Rect,
    render::Canvas,
    surface::Surface,
    video::Window,
};
use std::{
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{SyncSender, TrySendError, sync_channel},
    },
    thread::{self, JoinHandle},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

const FPS: u64 = 30;
const QUEUE_DEPTH: usize = 4;
type Frame = (u64, Vec<u8>);

pub(crate) struct Recording {
    start: Instant,
    next_frame: u64,
    available: Arc<AtomicUsize>,
    sender: Option<SyncSender<Frame>>,
    writer: Option<JoinHandle<std::io::Result<()>>>,
    image: Surface<'static>,
    path: PathBuf,
}

impl Recording {
    pub fn start([width, height]: [u32; 2]) -> Result<Self, Error> {
        let [_, _, width, height] = fit_frame([width, height], [width.min(1280), height.min(720)]);
        let (width, height) = ((width & !1).max(2), (height & !1).max(2));
        let image = Surface::new(width, height, PixelFormat::RGBA32)?;
        let directory = sdl3::filesystem::get_user_folder(sdl3::filesystem::Folder::VIDEOS)
            .map(|folder| folder.join("GameWaffle"))
            .or_else(|_| {
                sdl3::filesystem::get_pref_path("GameWaffle", "Player")
                    .map(|folder| folder.join("recordings"))
            })?;
        std::fs::create_dir_all(&directory)?;
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
        let path = directory.join(format!("GameWaffle-{timestamp}-{}.webm", std::process::id()));
        let mut child = Command::new("ffmpeg")
            .args([
                "-loglevel",
                "error",
                "-nostdin",
                "-n",
                "-f",
                "rawvideo",
                "-pixel_format",
                "rgba",
                "-video_size",
                &format!("{width}x{height}"),
                "-framerate",
                &FPS.to_string(),
                "-i",
                "pipe:0",
                "-c:v",
                "libvpx-vp9",
                "-deadline",
                "realtime",
                "-cpu-used",
                "8",
                "-lag-in-frames",
                "0",
                "-row-mt",
                "1",
                "-crf",
                "22",
                "-b:v",
                "0",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .map_err(|error| format!("Could not start FFmpeg: {error}"))?;
        let mut stdin = child.stdin.take().expect("FFmpeg stdin is piped");
        let (sender, receiver) = sync_channel::<Frame>(QUEUE_DEPTH);
        let available = Arc::new(AtomicUsize::new(QUEUE_DEPTH));
        let writer_slots = Arc::clone(&available);
        let writer = thread::spawn(move || {
            let result: std::io::Result<()> = (|| {
                let mut previous: Option<Frame> = None;
                for (index, frame) in receiver {
                    if let Some((last_index, last_frame)) = &previous {
                        for _ in last_index + 1..index {
                            stdin.write_all(last_frame)?;
                        }
                    }
                    stdin.write_all(&frame)?;
                    previous = Some((index, frame));
                    writer_slots.fetch_add(1, Ordering::Relaxed);
                }
                Ok(())
            })();
            drop(stdin);
            let status = child.wait()?;
            result?;
            if status.success() {
                Ok(())
            } else {
                Err(std::io::Error::other("FFmpeg could not save the recording"))
            }
        });
        Ok(Self {
            start: Instant::now(),
            next_frame: 0,
            available,
            sender: Some(sender),
            writer: Some(writer),
            image,
            path,
        })
    }

    pub fn capture(
        &mut self,
        canvas: &Canvas<Window>,
        extent: [u32; 2],
        game_x: f32,
        display: [u32; 2],
    ) -> Result<(), Error> {
        let index = (self.start.elapsed().as_micros() * u128::from(FPS) / 1_000_000) as u64;
        if index < self.next_frame {
            return Ok(());
        }
        self.next_frame = index + 1;
        // Check encoder capacity before forcing a GPU readback.
        if self
            .writer
            .as_ref()
            .is_some_and(|writer| writer.is_finished())
        {
            return Err("FFmpeg stopped recording".into());
        }
        if self
            .available
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |slots| {
                slots.checked_sub(1)
            })
            .is_err()
        {
            return Ok(());
        }
        let mut presentation = sdl3::sys::rect::SDL_FRect {
            x: 0.,
            y: 0.,
            w: 0.,
            h: 0.,
        };
        if !unsafe {
            sdl3::sys::render::SDL_GetRenderLogicalPresentationRect(canvas.raw(), &mut presentation)
        } {
            return Err(sdl3::get_error().into());
        }
        let scale_x = presentation.w / extent[0] as f32;
        let scale_y = presentation.h / extent[1] as f32;
        let left = (presentation.x + game_x * scale_x).round() as i32;
        let top = presentation.y.round() as i32;
        let width = (display[0] as f32 * scale_x).round().max(1.) as u32;
        let height = (display[1] as f32 * scale_y).round().max(1.) as u32;
        let source = canvas.read_pixels(Rect::new(left, top, width, height))?;
        let [tw, th] = [self.image.width(), self.image.height()];
        let converted;
        let image = if [source.width(), source.height()] == [tw, th] {
            if source.pixel_format() == PixelFormat::RGBA32 {
                &source
            } else {
                converted = source.convert_format(PixelFormat::RGBA32)?;
                &converted
            }
        } else {
            let [x, y, w, h] = fit_frame([source.width(), source.height()], [tw, th]);
            self.image.fill_rect(None, Color::BLACK)?;
            source.blit_scaled(
                None,
                &mut self.image,
                Rect::new(x as i32, y as i32, w, h),
                sdl3::sys::surface::SDL_SCALEMODE_NEAREST,
            )?;
            &self.image
        };
        let pitch = image.pitch() as usize;
        let row_bytes = tw as usize * 4;
        let pixels = image.with_lock(|bytes| {
            if pitch == row_bytes {
                return bytes[..row_bytes * th as usize].to_vec();
            }
            bytes
                .chunks_exact(pitch)
                .flat_map(|row| row[..row_bytes].iter().copied())
                .collect()
        });
        match self
            .sender
            .as_ref()
            .expect("encoder is running")
            .try_send((index, pixels))
        {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => {
                self.available.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }
            Err(TrySendError::Disconnected(_)) => Err("FFmpeg stopped recording".into()),
        }
    }

    pub fn finish(mut self) -> Result<PathBuf, Error> {
        self.close()?;
        Ok(self.path.clone())
    }

    fn close(&mut self) -> Result<(), Error> {
        self.sender.take();
        if let Some(writer) = self.writer.take() {
            writer.join().map_err(|_| "Recording encoder stopped")??;
        }
        Ok(())
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        if let Err(error) = self.close() {
            eprintln!("{error}");
        }
    }
}

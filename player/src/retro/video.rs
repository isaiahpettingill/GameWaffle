use crate::{Error, Game, draw, fit_frame, split};
use gamewaffle_runtime::display_cells::CELL_SIZE;
use sdl3::{
    pixels::{Color, PixelFormat},
    rect::Rect,
    render::{Canvas, FRect, Texture, TextureCreator},
    surface::{Surface, SurfaceContext},
    sys::surface::SDL_SCALEMODE_NEAREST,
};
use self_cell::self_cell;

// The Android core renders into memory owned by SDL surfaces. RetroArch owns
// the activity, so the private SDL copy cannot wait for SDLActivity callbacks.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
extern "C" fn __wrap_Android_WaitActiveAndLockActivity() -> bool {
    true
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
extern "C" fn __wrap_Android_UnlockActivityMutex() {}

struct RoomTextures<'a> {
    atlas: Texture<'a>,
    ripple: Option<Texture<'a>>,
    hd: Option<Texture<'a>>,
    gradient: crate::gradient::Layer<'a>,
    split: [split::Targets<'a>; 4],
}

struct CellSurfaces {
    source: Surface<'static>,
    cells: Surface<'static>,
    output: Surface<'static>,
}

self_cell!(
    struct CachedAtlas {
        owner: TextureCreator<SurfaceContext<'static>>,
        #[covariant]
        dependent: RoomTextures,
    }
);

pub(super) struct Video {
    canvas: Canvas<Surface<'static>>,
    presentation: Option<Surface<'static>>,
    cells: Option<CellSurfaces>,
    atlas: Option<(String, bool, bool, CachedAtlas)>,
    pub dimensions: [u32; 2],
    rectangles: Vec<FRect>,
}

impl Video {
    pub(super) fn display_size(game: &Game) -> [u32; 2] {
        let camera = game
            .runtime
            .game_settings()
            .display
            .unwrap_or(game.media.camera);
        camera.display_size()
    }

    pub fn new(game: &Game) -> Result<Self, Error> {
        let [w, h] = Self::display_size(game);
        let canvas = Surface::new(w, h, PixelFormat::XRGB8888)?.into_canvas()?;
        Ok(Self {
            canvas,
            presentation: None,
            cells: None,
            atlas: None,
            dimensions: [w, h].map(|axis| if game.media.display_cells().is_some() { axis * CELL_SIZE as u32 } else { axis }),
            rectangles: Vec::new(),
        })
    }
    pub fn frame(
        &mut self,
        game: &Game,
        output: super::VideoFn,
        environment: Option<super::EnvFn>,
    ) -> Result<(), Error> {
        let snapshot = game.runtime.view();
        let id = snapshot.room;
        let room = &game.media.rooms[id];
        let focus = snapshot
            .focus
            .or_else(|| {
                snapshot
                    .actors
                    .iter()
                    .find(|a| a.player == Some(0))
                    .map(|a| [a.x, a.y])
            })
            .unwrap_or([room.width as f32 / 2., room.height as f32 / 2.]);
        let cam = snapshot.game_settings.display.unwrap_or(game.media.camera);
        let display = Self::display_size(game);
        let cell_mode = game.media.display_cells();
        let output_dimensions = display.map(|axis| if cell_mode.is_some() { axis * CELL_SIZE as u32 } else { axis });
        if self.dimensions != output_dimensions {
            self.dimensions = output_dimensions;
            if let Some(environment) = environment {
                const SET_GEOMETRY: u32 = 37;
                let mut geometry = super::Geometry::new(output_dimensions);
                environment(SET_GEOMETRY, std::ptr::from_mut(&mut geometry).cast());
            }
        }
        let view = if game.media.runtime_abi >= 15 || snapshot.loop_axes.contains(&true) {
            snapshot.viewport.map(|pixel| pixel as u32)
        } else {
            gamewaffle_runtime::viewport_zoom(
                cam,
                [
                    display[0].saturating_mul(cam.zoom.max(1)),
                    display[1].saturating_mul(cam.zoom.max(1)),
                ],
                [
                    room.width,
                    snapshot
                        .room_settings
                        .camera_height
                        .unwrap_or_else(|| room.camera_height()),
                ],
                focus,
                snapshot.room_settings.zoom,
            )
        };
        let layout = split::Layout::for_frame(
            &snapshot,
            game.runtime.connected_player_mask(),
            display,
            [view[2], view[3]],
        );
        let split = layout.is_split();
        let [w, h] = if split { display } else { [view[2], view[3]] };
        let scale = if cell_mode.is_none() && snapshot.room_settings.shader_pipeline.is_none()
            && room.hd_strength(snapshot.room_settings.shader) > 0
        {
            2
        } else {
            1
        };
        let hd = !split && scale == 2;
        let ripple_active = !split
            && snapshot.room_settings.shader_pipeline.is_none()
            && room
                .ripple_settings(snapshot.room_settings.shader)
                .is_some();
        if self.canvas.surface().width() != w * scale || self.canvas.surface().height() != h * scale
        {
            self.atlas = None;
            self.canvas =
                Surface::new(w * scale, h * scale, PixelFormat::XRGB8888)?.into_canvas()?;
        }
        if self
            .atlas
            .as_ref()
            .is_none_or(|a| a.0 != id || a.1 != hd || a.2 != ripple_active)
        {
            let atlas = CachedAtlas::try_new(self.canvas.texture_creator(), |creator| {
                let ripple = if ripple_active {
                    Some(creator.create_texture_target(PixelFormat::RGBA32, w, h)?)
                } else {
                    None
                };
                Ok::<_, Error>(RoomTextures {
                    atlas: game.media.atlases[id].texture(creator)?,
                    ripple,
                    gradient: Default::default(),
                    split: Default::default(),
                    hd: if hd {
                        Some(creator.create_texture_streaming(PixelFormat::RGBA32, w * 2, h * 2)?)
                    } else {
                        None
                    },
                })
            })?;
            self.atlas = Some((id.to_owned(), hd, ripple_active, atlas));
        }
        self.atlas
            .as_mut()
            .unwrap()
            .3
            .with_dependent_mut(|creator, textures| {
                if split {
                    return split::draw(
                        &mut self.canvas,
                        creator,
                        game,
                        &snapshot,
                        &mut textures.atlas,
                        &layout,
                        &mut textures.split,
                        &mut self.rectangles,
                        None,
                        None,
                        scale,
                    );
                }
                let settings = snapshot.room_settings;
                let origin = crate::scene_origin(game, &snapshot, view, layout.focus);
                let gradient = textures.gradient.get(
                    creator,
                    settings.background_gradient.as_ref(),
                    [w, h],
                    origin,
                    [room.width, room.height],
                    settings.background.as_deref().unwrap_or(&room.background),
                    game.media.color_profile,
                )?;
                draw(
                    &mut self.canvas,
                    game,
                    &snapshot,
                    &mut textures.atlas,
                    [w, h],
                    origin,
                    &mut self.rectangles,
                    textures.ripple.as_mut(),
                    textures.hd.as_mut(),
                    gradient,
                    None,
                    None,
                )
            })?;
        self.canvas.present();
        let mut surface = self.canvas.surface();
        let output_scale = if cell_mode.is_some() { CELL_SIZE as u32 } else { scale };
        let pixel_grid = matches!(cell_mode, Some(gamewaffle_runtime::display_cells::DisplayCells::Pixel));
        let cell_pitch = if pixel_grid {
            (display[0] * output_scale / w).min(display[1] * output_scale / h).max(1)
        } else { output_scale };
        if let Some(mode) = cell_mode {
            let [cw, ch] = [w * cell_pitch, h * cell_pitch];
            if self.cells.as_ref().is_none_or(|buffers| {
                buffers.source.width() != w || buffers.source.height() != h
                    || buffers.cells.width() != cw || buffers.cells.height() != ch
            }) {
                self.cells = Some(CellSurfaces {
                    source: Surface::new(w, h, PixelFormat::RGBA32)?,
                    cells: Surface::new(cw, ch, PixelFormat::RGBA32)?,
                    output: Surface::new(cw, ch, PixelFormat::XRGB8888)?,
                });
            }
            let CellSurfaces { source: rgba, cells, output } = self.cells.as_mut().unwrap();
            surface.blit(None, rgba, None)?;
            let pitch = cells.pitch() as usize;
            rgba.with_lock(|source| cells.with_lock_mut(|target| {
                let background = snapshot.room_settings.background.as_deref().unwrap_or(&room.background);
                let background = gamewaffle_runtime::gradient::rgb(background).unwrap_or([23, 24, 41]);
                mode.draw(game.media.color_profile, background, cell_pitch as usize, source, [w as usize, h as usize],
                    rgba.pitch() as usize, target, pitch);
            }));
            cells.blit(None, output, None)?;
            surface = output;
        }
        let [width, height] = display.map(|pixels| pixels * output_scale);
        if display != [w, h] {
            if self
                .presentation
                .as_ref()
                .is_none_or(|surface| surface.width() != width || surface.height() != height)
            {
                self.presentation = Some(Surface::new(width, height, PixelFormat::XRGB8888)?);
            }
            let output = self.presentation.as_mut().unwrap();
            output.fill_rect(None, Color::RGB(14, 14, 22))?;
            let [x, y, fit_w, fit_h] = if pixel_grid {
                [(width - w * cell_pitch) / 2, (height - h * cell_pitch) / 2, w * cell_pitch, h * cell_pitch]
            } else { fit_frame([w, h], display).map(|pixels| pixels * output_scale) };
            surface.blit_scaled(
                None,
                output,
                Rect::new(x as i32, y as i32, fit_w, fit_h),
                SDL_SCALEMODE_NEAREST,
            )?;
            surface = output;
        }
        surface.with_lock(|pixels| {
            output(
                pixels.as_ptr().cast(),
                surface.width(),
                surface.height(),
                surface.pitch() as usize,
            )
        });
        Ok(())
    }
}

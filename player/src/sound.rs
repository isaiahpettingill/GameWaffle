use crate::media::Sound;
use gamewaffle_runtime::SoundCommand;
use sdl3::{
    AudioSubsystem,
    audio::{AudioFormat, AudioSpec, AudioStreamOwner},
};
use std::{cell::RefCell, collections::BTreeMap, io::Cursor, rc::Rc, sync::mpsc, thread};
use symphonia::core::{
    audio::SampleBuffer, formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions,
    probe::Hint,
};

const SAMPLE_LIMIT: usize = 32 * 1024 * 1024;
type Error = Box<dyn std::error::Error>;
pub(super) struct Samples {
    pub(super) channels: u8,
    pub(super) rate: u32,
    pub(super) pcm: Vec<f32>,
}

struct Chunks<F> {
    emit: F,
    buffer: Vec<f32>,
    written: usize,
}

impl<F: FnMut(Samples) -> Result<(), Error>> Chunks<F> {
    fn push(
        &mut self,
        channels: u8,
        rate: u32,
        samples: impl IntoIterator<Item = f32>,
    ) -> Result<(), Error> {
        self.buffer.extend(samples);
        if self.written + self.buffer.len() > SAMPLE_LIMIT {
            return Err("Audio exceeds sample limit".into());
        }
        // Start with a small buffer, then send larger batches to keep handoff overhead low.
        if self.buffer.len() >= if self.written == 0 { 4096 } else { 32768 } {
            self.flush(channels, rate)?;
        }
        Ok(())
    }

    fn flush(&mut self, channels: u8, rate: u32) -> Result<(), Error> {
        if !self.buffer.is_empty() {
            self.written += self.buffer.len();
            (self.emit)(Samples {
                channels,
                rate,
                pcm: std::mem::take(&mut self.buffer),
            })?;
        }
        Ok(())
    }
}

fn decode_opus(
    bytes: &[u8],
    output: &mut Chunks<impl FnMut(Samples) -> Result<(), Error>>,
) -> Result<(u8, u32), Error> {
    let mut source = ogg::PacketReader::new(Cursor::new(bytes));
    let header = source.read_packet_expected()?;
    if header.data.len() < 19 || !header.data.starts_with(b"OpusHead") || header.data[18] != 0 {
        return Err("Use mono or stereo Ogg Opus with channel mapping 0".into());
    }
    let channels = header.data[9];
    let count = usize::from(channels);
    let skip = usize::from(u16::from_le_bytes([header.data[10], header.data[11]]));
    let gain =
        10f32.powf(f32::from(i16::from_le_bytes([header.data[16], header.data[17]])) / 5120.);
    let mut decoder = opus_decoder::OpusDecoder::new(48000, count)?;
    let tags = source.read_packet_expected()?;
    if !tags.data.starts_with(b"OpusTags") {
        return Err("Opus tags are missing".into());
    }
    let mut buffer = [0.; 11520];
    let mut remaining = skip;
    while let Some(packet) = source.read_packet()? {
        if packet.stream_serial() != header.stream_serial() {
            continue;
        }
        let samples = decoder.decode_float(&packet.data, &mut buffer, false)?;
        let start = remaining.min(samples);
        remaining -= start;
        let last = packet.last_in_stream() && packet.absgp_page() != u64::MAX;
        let mut end = samples * count;
        if last {
            let length = packet
                .absgp_page()
                .saturating_sub(skip as u64)
                .saturating_mul(count as u64);
            output.buffer.truncate(
                length
                    .saturating_sub(output.written as u64)
                    .min(SAMPLE_LIMIT as u64) as usize,
            );
            let remaining = length.saturating_sub((output.written + output.buffer.len()) as u64);
            end = (start * count) + remaining.min((end - start * count) as u64) as usize;
        }
        output.push(
            channels,
            48000,
            buffer[start * count..end].iter().map(|v| *v * gain),
        )?;
        if last {
            break;
        }
    }
    Ok((channels, 48000))
}

fn decode_into(
    sound: &Sound,
    output: &mut Chunks<impl FnMut(Samples) -> Result<(), Error>>,
) -> Result<(u8, u32), Error> {
    if sound.format == "qoa" {
        let input = &sound.data;
        let first = input.get(8..16).ok_or("Missing QOA frame")?;
        let channels = first[0];
        let rate = u32::from_be_bytes([0, first[1], first[2], first[3]]);
        if !(1..=2).contains(&channels) || !(8000..=384000).contains(&rate) {
            return Err("Unsupported QOA format".into());
        }
        let mut decoder = qoa::Decoder::<2>::new();
        let mut at = 0;
        let mut buffer = [0; 10240];
        while at < input.len() {
            let result = decoder
                .decode(&input[at..], &mut buffer)
                .map_err(|e| format!("QOA: {e:?}"))?;
            if result.consumed == 0 && result.produced == 0 {
                break;
            }
            at += result.consumed;
            output.push(
                channels,
                rate,
                buffer[..result.produced]
                    .iter()
                    .map(|&value| f32::from(value) / 32768.),
            )?;
        }
        return Ok((channels, rate));
    }
    if sound.format == "opus" || sound.data.get(28..36) == Some(b"OpusHead") {
        return decode_opus(&sound.data, output);
    }
    let source = MediaSourceStream::new(
        Box::new(Cursor::new(sound.data.clone())),
        Default::default(),
    );
    let mut format = symphonia::default::get_probe()
        .format(
            &Hint::new(),
            source,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )?
        .format;
    let track = format.default_track().ok_or("Audio track is missing")?;
    let id = track.id;
    let channels = track
        .codec_params
        .channels
        .ok_or("Audio channels are missing")?
        .count() as u8;
    let rate = track
        .codec_params
        .sample_rate
        .ok_or("Audio sample rate is missing")?;
    let mut decoder =
        symphonia::default::get_codecs().make(&track.codec_params, &Default::default())?;
    loop {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(symphonia::core::errors::Error::IoError(e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(e) => return Err(e.into()),
        };
        if packet.track_id() != id {
            continue;
        }
        let data = decoder.decode(&packet)?;
        let mut samples = SampleBuffer::<f32>::new(data.capacity() as u64, *data.spec());
        samples.copy_interleaved_ref(data);
        output.push(channels, rate, samples.samples().iter().copied())?;
    }
    Ok((channels, rate))
}

fn decode_chunks(
    sound: &Sound,
    emit: impl FnMut(Samples) -> Result<(), Error>,
) -> Result<(u8, u32), Error> {
    let mut output = Chunks {
        emit,
        buffer: Vec::new(),
        written: 0,
    };
    let (channels, rate) = decode_into(sound, &mut output)?;
    output.flush(channels, rate)?;
    Ok((channels, rate))
}

#[cfg(feature = "libretro")]
pub(super) fn decode(sound: &Sound) -> Result<Samples, Error> {
    let mut pcm = Vec::new();
    let (channels, rate) = decode_chunks(sound, |chunk| {
        pcm.extend(chunk.pcm);
        Ok(())
    })?;
    Ok(Samples {
        channels,
        rate,
        pcm,
    })
}

struct Clip {
    channels: u8,
    rate: u32,
    chunks: Vec<Vec<f32>>,
    finished: bool,
    looping: bool,
}

struct Voice {
    stream: AudioStreamOwner,
    data: Rc<RefCell<Clip>>,
    entity: Option<u32>,
    room_track: Option<usize>,
    chunk: usize,
    cursor: usize,
}

struct Play {
    room_track: Option<usize>,
    gain: f32,
    entity: Option<u32>,
}

type DecodeJob = (u64, String, Sound);
enum DecodeEvent {
    Chunk(Samples),
    Finished(Result<(), String>),
}
type DecodeResult = (u64, String, DecodeEvent);

pub struct Mixer {
    audio: Option<AudioSubsystem>,
    decoded: BTreeMap<String, Option<Rc<RefCell<Clip>>>>,
    pending: BTreeMap<String, Vec<Play>>,
    jobs: [mpsc::Sender<DecodeJob>; 3],
    completed: mpsc::Receiver<DecodeResult>,
    generation: u64,
    voices: Vec<Voice>,
    tracks: [(Option<String>, u32); 2],
}

impl Mixer {
    pub fn new(audio: Option<AudioSubsystem>) -> Self {
        let (done, completed) = mpsc::channel();
        // Music, ambience and effects don't wait for each other's decoders.
        let jobs = std::array::from_fn(|_| {
            let (jobs, work) = mpsc::channel::<DecodeJob>();
            if audio.is_some() {
                let done = done.clone();
                thread::spawn(move || {
                    while let Ok((generation, id, sound)) = work.recv() {
                        let result = decode_chunks(&sound, |samples| {
                            done.send((generation, id.clone(), DecodeEvent::Chunk(samples)))
                                .map_err(|_| "Audio mixer closed")?;
                            Ok(())
                        })
                        .map(|_| ())
                        .map_err(|error| error.to_string());
                        if done
                            .send((generation, id, DecodeEvent::Finished(result)))
                            .is_err()
                        {
                            break;
                        }
                    }
                });
            }
            jobs
        });
        Self {
            audio,
            decoded: BTreeMap::new(),
            pending: BTreeMap::new(),
            jobs,
            completed,
            generation: 0,
            voices: Vec::new(),
            tracks: Default::default(),
        }
    }
    fn play_voice(
        &mut self,
        id: &str,
        sounds: &BTreeMap<String, Sound>,
        room_track: Option<usize>,
        gain: f32,
        entity: Option<u32>,
    ) -> Result<(), Error> {
        let Some(sound) = sounds.get(id).filter(|_| self.audio.is_some()) else {
            return Ok(());
        };
        let play = Play {
            room_track,
            gain,
            entity,
        };
        if let Some(samples) = self.decoded.get(id) {
            return match samples.clone() {
                Some(samples) => self.start_voice(samples, play),
                None => Ok(()),
            };
        }
        if room_track.is_none()
            && (self.pending.len() >= 16
                || self
                    .pending
                    .values()
                    .flatten()
                    .filter(|play| play.room_track.is_none())
                    .count()
                    >= 14)
        {
            return Ok(());
        }
        if !self.pending.contains_key(id) {
            self.jobs[room_track.unwrap_or(2)]
                .send((self.generation, id.into(), sound.clone()))
                .map_err(|_| "Audio decoder stopped")?;
        }
        self.pending.entry(id.into()).or_default().push(play);
        Ok(())
    }
    fn start_voice(
        &mut self,
        data: Rc<RefCell<Clip>>,
        Play {
            room_track,
            gain,
            entity,
        }: Play,
    ) -> Result<(), Error> {
        let Some(audio) = &self.audio else {
            return Ok(());
        };
        if room_track.is_none()
            && self
                .voices
                .iter()
                .filter(|voice| voice.room_track.is_none())
                .count()
                >= 14
        {
            return Ok(());
        }
        let spec = {
            let clip = data.borrow();
            AudioSpec::new(
                Some(clip.rate as i32),
                Some(clip.channels as i32),
                Some(AudioFormat::f32_sys()),
            )
        };
        let stream = audio
            .default_playback_device()
            .open_device_stream(Some(&spec))?;
        stream.set_gain(gain)?;
        stream.resume()?;
        self.voices.push(Voice {
            stream,
            data,
            entity,
            room_track,
            chunk: 0,
            cursor: 0,
        });
        Ok(())
    }
    pub fn apply(
        &mut self,
        command: &SoundCommand,
        sounds: &BTreeMap<String, Sound>,
    ) -> Result<(), Error> {
        match command {
            SoundCommand::Play { entity, sound } => {
                self.play_voice(sound, sounds, None, 0.65, Some(*entity))
            }
            SoundCommand::Stop { entity } => {
                self.voices.retain(|voice| voice.entity != Some(*entity));
                for plays in self.pending.values_mut() {
                    plays.retain(|play| play.entity != Some(*entity));
                }
                Ok(())
            }
            SoundCommand::RoomChanged => {
                for voice in &mut self.voices {
                    voice.entity = None;
                }
                for play in self.pending.values_mut().flatten() {
                    play.entity = None;
                }
                Ok(())
            }
        }
    }
    pub fn room(
        &mut self,
        tracks: [Option<&str>; 2],
        restarts: [u32; 2],
        sounds: &BTreeMap<String, Sound>,
    ) {
        for (channel, (id, gain)) in tracks.into_iter().zip([0.55, 0.4]).enumerate() {
            let (current, generation) = &self.tracks[channel];
            let restart = restarts[channel];
            if current.as_deref() == id && *generation == restart {
                continue;
            }
            self.voices
                .retain(|voice| voice.room_track != Some(channel));
            for plays in self.pending.values_mut() {
                plays.retain(|play| play.room_track != Some(channel));
            }
            self.tracks[channel] = (id.map(str::to_owned), restart);
            if let Some(id) = id
                && let Err(error) = self.play_voice(id, sounds, Some(channel), gain, None)
            {
                eprintln!("{error}");
            }
        }
    }
    pub fn reset(&mut self) {
        self.voices.clear();
        self.decoded.clear();
        self.pending.clear();
        self.generation += 1;
        self.tracks = Default::default();
    }
    pub fn update(&mut self) {
        for _ in 0..64 {
            let Ok((generation, id, event)) = self.completed.try_recv() else {
                break;
            };
            if generation != self.generation {
                continue;
            }
            match event {
                DecodeEvent::Chunk(samples) => {
                    if let Some(Some(clip)) = self.decoded.get(&id) {
                        clip.borrow_mut().chunks.push(samples.pcm);
                        continue;
                    }
                    let plays = self.pending.remove(&id).unwrap_or_default();
                    let clip = Rc::new(RefCell::new(Clip {
                        channels: samples.channels,
                        rate: samples.rate,
                        chunks: vec![samples.pcm],
                        finished: false,
                        looping: false,
                    }));
                    self.decoded.insert(id, Some(clip.clone()));
                    for play in plays {
                        if let Err(error) = self.start_voice(clip.clone(), play) {
                            eprintln!("{error}");
                        }
                    }
                }
                DecodeEvent::Finished(result) => {
                    if let Some(Some(clip)) = self.decoded.get(&id) {
                        let mut clip = clip.borrow_mut();
                        clip.finished = true;
                        clip.looping = result.is_ok();
                    }
                    self.pending.remove(&id);
                    if let Err(error) = result {
                        eprintln!("Audio {id}: {error}");
                        self.decoded.insert(id, None);
                    } else {
                        self.decoded.entry(id).or_insert(None);
                    }
                }
            }
        }
        self.voices.retain_mut(|voice| {
            let Ok(queued) = voice.stream.queued_bytes() else {
                return false;
            };
            let clip = voice.data.borrow();
            let channels = usize::from(clip.channels);
            if queued as usize >= clip.rate as usize * channels / 2 {
                return true;
            }
            if voice.chunk == clip.chunks.len() {
                if !clip.finished {
                    return true;
                }
                if voice.room_track.is_none() || !clip.looping {
                    return queued > 0;
                }
                voice.chunk = 0;
            }
            let mut budget = 4096 / channels * channels;
            while budget > 0
                && let Some(pcm) = clip.chunks.get(voice.chunk)
            {
                let end = (voice.cursor + budget).min(pcm.len());
                if voice.stream.put_data_f32(&pcm[voice.cursor..end]).is_err() {
                    return false;
                }
                budget -= end - voice.cursor;
                voice.cursor = end;
                if end == pcm.len() {
                    voice.chunk += 1;
                    voice.cursor = 0;
                }
            }
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn room_music_decodes_in_background_and_does_not_start_after_leaving() {
        sdl3::hint::set("SDL_AUDIO_DRIVER", "dummy");
        let sdl = sdl3::init().unwrap();
        let mut mixer = Mixer::new(Some(sdl.audio().unwrap()));
        let mut wav = b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\x04\0\0\0".to_vec();
        wav.extend([0; 4]);
        let sounds = BTreeMap::from([(
            "music".into(),
            Sound {
                format: "wav".into(),
                data: wav,
            },
        )]);
        mixer.room([Some("music"), None], [0; 2], &sounds);
        assert!(mixer.pending.contains_key("music"));
        assert!(mixer.voices.is_empty());
        mixer.room([None; 2], [0; 2], &sounds);
        let start = Instant::now();
        while !mixer.decoded.contains_key("music") {
            assert!(
                start.elapsed() < Duration::from_secs(3),
                "audio worker did not finish"
            );
            mixer.update();
            thread::yield_now();
        }
        assert!(mixer.voices.is_empty());
        mixer.room([Some("music"), None], [0; 2], &sounds);
        assert_eq!(mixer.voices.len(), 1);

        // Hold back EOF and all later chunks; queued audio must not depend on either.
        mixer.reset();
        let (jobs, work) = mpsc::channel::<DecodeJob>();
        let (done, completed) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        mixer.jobs[0] = jobs;
        mixer.completed = completed;
        let worker = thread::spawn(move || {
            let (generation, id, sound) = work.recv().unwrap();
            let mut first = true;
            decode_chunks(&sound, |samples| {
                done.send((generation, id.clone(), DecodeEvent::Chunk(samples)))
                    .unwrap();
                if std::mem::take(&mut first) {
                    gate.recv()?;
                }
                Ok(())
            })
            .unwrap();
            done.send((generation, id, DecodeEvent::Finished(Ok(()))))
                .unwrap();
        });
        let mut sounds = sounds;
        let wav = &mut sounds.get_mut("music").unwrap().data;
        let size = 128_000u32;
        wav[4..8].copy_from_slice(&(size + 36).to_le_bytes());
        wav[40..44].copy_from_slice(&size.to_le_bytes());
        wav.resize(size as usize + 44, 0);
        mixer.room([Some("music"), None], [0; 2], &sounds);
        let start = Instant::now();
        while mixer.voices.is_empty() {
            assert!(
                start.elapsed() < Duration::from_secs(3),
                "first audio buffer never played"
            );
            mixer.update();
            thread::yield_now();
        }
        let voice = &mixer.voices[0];
        let clip = voice.data.borrow();
        assert!(!clip.finished);
        assert_eq!(clip.chunks.len(), 1);
        assert!(clip.chunks[0].len() < size as usize / 2);
        assert!(voice.chunk > 0 || voice.cursor > 0);
        drop(clip);
        release.send(()).unwrap();
        worker.join().unwrap();
    }
}

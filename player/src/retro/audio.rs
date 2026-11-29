use crate::{
    Game,
    sound::{Samples, decode},
};
use gamewaffle_runtime::SoundCommand;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, rc::Rc};

struct Voice {
    id: String,
    entity: Option<u32>,
    sample: Rc<Samples>,
    position: u64,
    gain: f32,
    room_track: Option<usize>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct SavedAudio {
    tracks: [Option<String>; 2],
    #[serde(default)]
    track_restarts: [u32; 2],
    voices: Vec<SavedVoice>,
}

#[derive(Deserialize, Serialize)]
struct SavedVoice {
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    entity: Option<u32>,
    position: u64,
    gain: f32,
    looping: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    room_track: Option<usize>,
}

#[derive(Default)]
pub(super) struct Audio {
    cache: BTreeMap<String, Option<Rc<Samples>>>,
    voices: Vec<Voice>,
    tracks: [Option<String>; 2],
    track_restarts: [u32; 2],
}

impl Audio {
    pub fn save(&self) -> SavedAudio {
        SavedAudio {
            tracks: self.tracks.clone(),
            track_restarts: self.track_restarts,
            voices: self
                .voices
                .iter()
                .map(|voice| SavedVoice {
                    id: voice.id.clone(),
                    entity: voice.entity,
                    position: voice.position,
                    gain: voice.gain,
                    looping: voice.room_track.is_some(),
                    room_track: voice.room_track,
                })
                .collect(),
        }
    }

    pub fn restore(&mut self, game: &Game, state: SavedAudio) {
        self.voices.clear();
        let mut restored_tracks = [false; 2];
        for voice in state.voices.into_iter().take(16) {
            if !(0.0..=1.0).contains(&voice.gain) {
                continue;
            }
            let room_track = if voice.looping {
                let Some(channel) = voice.room_track.filter(|index| *index < 2).or_else(|| {
                    state.tracks.iter().enumerate().position(|(index, id)| {
                        !restored_tracks[index] && id.as_deref() == Some(&voice.id)
                    })
                }) else { continue };
                if restored_tracks[channel] { continue; }
                restored_tracks[channel] = true;
                Some(channel)
            } else {
                None
            };
            let prev = self.voices.len();
            self.play(game, &voice.id, voice.gain, room_track, voice.entity);
            if let Some(restored) = self.voices.get_mut(prev) {
                restored.position = voice.position;
            }
        }
        self.tracks = state.tracks;
        self.track_restarts = state.track_restarts;
    }

    fn play(&mut self, game: &Game, id: &str, gain: f32, room_track: Option<usize>, entity: Option<u32>) {
        if room_track.is_none() && self.voices.iter().filter(|voice| voice.room_track.is_none()).count() >= 14 {
            return;
        }
        let Some(sound) = game.media.audio.get(id) else {
            return;
        };
        if !self.cache.contains_key(id) {
            let sample = decode(sound)
                .map_err(|err| eprintln!("GameWaffle audio {id}: {err}"))
                .ok()
                .filter(|s| s.channels > 0 && s.rate > 0 && s.pcm.len() >= usize::from(s.channels))
                .map(Rc::new);
            self.cache.insert(id.to_owned(), sample);
        }
        if let Some(sample) = &self.cache[id] {
            self.voices.push(Voice {
                id: id.to_owned(),
                entity,
                sample: sample.clone(),
                position: 0,
                gain,
                room_track,
            });
        }
    }
    pub fn frame(&mut self, game: &Game, output: &mut [i16; 1600]) {
        let room = &game.media.rooms[game.runtime.room()];
        let settings = game.runtime.room_settings();
        let music = crate::active_track(&settings.music, &room.music);
        let ambience = crate::active_track(&settings.ambience, &room.ambience);
        for (channel, (id, gain)) in [(music, 0.55), (ambience, 0.4)].into_iter().enumerate() {
            let restart = settings.audio_restarts[channel];
            if self.tracks[channel].as_deref() == id && self.track_restarts[channel] == restart {
                continue;
            }
            self.voices.retain(|voice| voice.room_track != Some(channel));
            self.tracks[channel] = id.map(str::to_owned);
            self.track_restarts[channel] = restart;
            if let Some(id) = id {
                self.play(game, id, gain, Some(channel), None);
            }
        }
        for command in game.runtime.sounds() {
            match command {
                SoundCommand::Play { entity, sound } => self.play(game, sound, 0.65, None, Some(*entity)),
                SoundCommand::Stop { entity } => self.voices.retain(|voice| voice.entity != Some(*entity)),
                SoundCommand::RoomChanged => {
                    for voice in &mut self.voices {
                        voice.entity = None;
                    }
                }
            }
        }
        let mut mix = [0f32; 1600];
        self.voices.retain_mut(|v| {
            let channels = usize::from(v.sample.channels);
            let end = (v.sample.pcm.len() / channels) as u64 * 48000;
            for pair in mix.chunks_exact_mut(2) {
                if v.position >= end {
                    if v.room_track.is_none() {
                        return false;
                    }
                    v.position %= end;
                }
                let i = (v.position / 48000) as usize * channels;
                pair[0] += v.sample.pcm[i] * v.gain;
                pair[1] += v.sample.pcm[i + usize::from(channels > 1)] * v.gain;
                v.position += u64::from(v.sample.rate);
            }
            true
        });
        for (out, sample) in output.iter_mut().zip(mix) {
            *out = (sample.clamp(-1., 1.) * 32767.).round() as i16;
        }
    }
}

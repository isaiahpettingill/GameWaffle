//! Native conversion of authored sound assets to cartridge audio.

use crate::generated_cache::GeneratedCache;
use gamewaffle_asset_codec::encode_stereo_qoa;
pub use gamewaffle_asset_codec::wav_to_qoa;
use rustysynth::{MidiFile, MidiFileSequencer, SoundFont, Synthesizer, SynthesizerSettings};
use sha2::{Digest, Sha256};
use std::{f32::consts::FRAC_1_SQRT_2, sync::Arc};

const MIDI_SAMPLE_RATE: u32 = 32_000;

pub fn midi_to_qoa(midi: &[u8], font: &[u8]) -> Result<Vec<u8>, String> {
    if midi.len() > 8 * 1024 * 1024 || font.len() > 64 * 1024 * 1024 {
        return Err("MIDI or SoundFont exceeds the size limit".into());
    }
    static CACHE: GeneratedCache<Vec<u8>> = GeneratedCache::new(32 * 1024 * 1024);
    let mut hash = Sha256::new();
    hash.update((midi.len() as u64).to_le_bytes());
    hash.update(midi);
    hash.update(font);
    CACHE.get_or_build(hash.finalize().into(), || {
        let data = render_midi(midi, font)?;
        let bytes = data.len();
        Ok((data, bytes))
    })
}

fn render_midi(mut midi: &[u8], mut font: &[u8]) -> Result<Vec<u8>, String> {
    let midi = Arc::new(MidiFile::new(&mut midi).map_err(|error| error.to_string())?);
    let seconds = midi.get_length();
    if !(0.0..=600.0).contains(&seconds) || seconds == 0.0 {
        return Err("Choose MIDI music between zero and ten minutes".into());
    }
    let font = Arc::new(SoundFont::new(&mut font).map_err(|error| error.to_string())?);
    let synth = Synthesizer::new(&font, &SynthesizerSettings::new(MIDI_SAMPLE_RATE as i32))
        .map_err(|error| error.to_string())?;
    let mut sequencer = MidiFileSequencer::new(synth);
    sequencer.play(&midi, false);
    let count = (seconds * f64::from(MIDI_SAMPLE_RATE)).ceil() as usize;
    let mut samples = vec![0.0; count * 2];
    let (left, right) = samples.split_at_mut(count);
    sequencer.render(left, right);
    encode_stereo_qoa(MIDI_SAMPLE_RATE, left, right, Some(FRAC_1_SQRT_2))
}

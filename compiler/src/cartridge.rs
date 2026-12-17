//! Encode the version 3 cartridge envelope from compiled CBOR sections.

use ed25519_dalek::{Signer, SigningKey};
use miniz_oxide::deflate::compress_to_vec;

const MAGIC_AND_VERSION: &[u8; 6] = b"GWAF\0\x03";
const HEADER_SIZE: usize = 22;
const SIGNATURE_SIZE: usize = 96;
const MAX_CARD: usize = 2 * 1024 * 1024 + 8192;
const MAX_SIMULATION: usize = 32 * 1024 * 1024;
const MAX_CARTRIDGE: usize = 256 * 1024 * 1024;

pub fn seal(
    card: &[u8],
    simulation: &[u8],
    media: &[u8],
    key: &SigningKey,
) -> Result<Vec<u8>, &'static str> {
    if card.is_empty() || card.len() > MAX_CARD {
        return Err("Invalid cartridge display data size");
    }
    if simulation.is_empty() || simulation.len() > MAX_SIMULATION {
        return Err("Invalid cartridge simulation data size");
    }
    if media.is_empty() || media.len() > MAX_CARTRIDGE {
        return Err("Invalid cartridge media size");
    }

    let prepared = Prepared {
        card: card.to_vec(),
        simulation_packed: compress_to_vec(simulation, 6),
        simulation_size: simulation.len(),
    };
    prepared.pack_bytes(media, key)
}

pub struct Prepared {
    card: Vec<u8>,
    simulation_packed: Vec<u8>,
    simulation_size: usize,
}

impl Prepared {
    fn pack_bytes(&self, media: &[u8], key: &SigningKey) -> Result<Vec<u8>, &'static str> {
        if media.is_empty() || media.len() > MAX_CARTRIDGE {
            return Err("Invalid cartridge media size");
        }
        let media_packed = compress_to_vec(media, 3);
        let saved = media.len().saturating_sub(media_packed.len());
        let (media, expanded_media_size) = if saved >= 64 && saved >= media.len().div_ceil(32) {
            (media_packed.as_slice(), media.len())
        } else {
            (media, 0)
        };
        bundle(&self.card, &self.simulation_packed, self.simulation_size, media, expanded_media_size, key)
    }

    pub fn pack(&self, media: &impl serde::Serialize, key: &SigningKey) -> Result<Vec<u8>, String> {
        self.pack_bytes(&section(media)?, key).map_err(str::to_owned)
    }
}

fn bundle(
    card: &[u8], simulation: &[u8], simulation_size: usize,
    media: &[u8], expanded_media_size: usize, key: &SigningKey,
) -> Result<Vec<u8>, &'static str> {
    let total = HEADER_SIZE + card.len() + simulation.len() + media.len() + SIGNATURE_SIZE;
    if total > MAX_CARTRIDGE {
        return Err("Cartridge exceeds 256 MiB");
    }

    let mut bytes = Vec::with_capacity(total);
    bytes.extend(MAGIC_AND_VERSION);
    for size in [simulation.len(), simulation_size, card.len(), expanded_media_size] {
        bytes.extend((size as u32).to_le_bytes());
    }
    bytes.extend(card);
    bytes.extend(simulation);
    bytes.extend(media);
    let signature = key.sign(&bytes);
    bytes.extend(key.verifying_key().to_bytes());
    bytes.extend(signature.to_bytes());
    Ok(bytes)
}

/// Rewrite a cartridge just built by Studio, leaving its packed media untouched.
pub(crate) fn rewrite_simulation<T: serde::de::DeserializeOwned + serde::Serialize>(
    bytes: &[u8], key: &SigningKey, edit: impl FnOnce(&mut T) -> Result<(), String>,
) -> Result<Vec<u8>, String> {
    if bytes.len() < HEADER_SIZE + SIGNATURE_SIZE || !bytes.starts_with(MAGIC_AND_VERSION) {
        return Err("Invalid Studio cartridge".into());
    }
    let size = |at| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let end = bytes.len() - SIGNATURE_SIZE;
    let simulation_start = HEADER_SIZE.checked_add(size(14)).ok_or("Invalid cartridge card size")?;
    let media_start = simulation_start.checked_add(size(6)).filter(|&start| start < end).ok_or("Invalid cartridge sections")?;
    let expanded = size(10);
    if expanded > MAX_SIMULATION { return Err("Invalid cartridge simulation size".into()); }
    let plain = miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes[simulation_start..media_start], expanded)
        .map_err(|_| "Cannot read the Studio simulation")?;
    if plain.len() != expanded { return Err("Invalid cartridge simulation size".into()); }
    let mut simulation: T = ciborium::from_reader(plain.as_slice()).map_err(|error| error.to_string())?;
    edit(&mut simulation)?;
    let updated = section(&simulation)?;
    if updated.len() > MAX_SIMULATION { return Err("Cartridge simulation exceeds 32 MiB".into()); }
    bundle(&bytes[HEADER_SIZE..simulation_start], &compress_to_vec(&updated, 3), updated.len(),
        &bytes[media_start..end], size(18), key).map_err(str::to_owned)
}

fn section(value: &impl serde::Serialize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    ciborium::into_writer(value, &mut bytes).map_err(|error| error.to_string())?;
    Ok(bytes)
}

pub fn prepare(
    card: &impl serde::Serialize,
    simulation: &impl serde::Serialize,
) -> Result<Prepared, String> {
    let card = section(card)?;
    if card.is_empty() || card.len() > MAX_CARD {
        return Err("Invalid cartridge display data size".into());
    }
    let simulation = section(simulation)?;
    if simulation.is_empty() || simulation.len() > MAX_SIMULATION {
        return Err("Invalid cartridge simulation data size".into());
    }
    Ok(Prepared {
        card,
        simulation_size: simulation.len(),
        simulation_packed: compress_to_vec(&simulation, 6),
    })
}

pub fn encode(
    card: &impl serde::Serialize,
    simulation: &impl serde::Serialize,
    media: &impl serde::Serialize,
    key: &SigningKey,
) -> Result<Vec<u8>, String> {
    prepare(card, simulation)?.pack(media, key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::Signature;
    use miniz_oxide::inflate::decompress_to_vec;

    #[test]
    fn signs_and_writes_both_media_modes() {
        let key = SigningKey::from_bytes(&[42; 32]);
        let card = b"card";
        let simulation = b"simulation";
        let short = b"media";
        let long = vec![7; 8192];
        for (media, compress) in [(short.as_slice(), false), (long.as_slice(), true)] {
            let bytes = seal(card, simulation, media, &key).unwrap();
            let end = bytes.len() - SIGNATURE_SIZE;
            let at =
                |offset| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize;
            assert_eq!(&bytes[..6], MAGIC_AND_VERSION);
            assert_eq!(at(10), simulation.len());
            assert_eq!(at(14), card.len());
            assert_eq!(&bytes[22..22 + card.len()], card);
            let sim_start = 22 + card.len();
            let media_start = sim_start + at(6);
            assert_eq!(
                decompress_to_vec(&bytes[sim_start..media_start]).unwrap(),
                simulation
            );
            if compress {
                assert_eq!(at(18), media.len());
                assert_eq!(decompress_to_vec(&bytes[media_start..end]).unwrap(), media);
            } else {
                assert_eq!(at(18), 0);
                assert_eq!(&bytes[media_start..end], media);
            }
            let public = key.verifying_key();
            assert_eq!(&bytes[end..end + 32], public.as_bytes());
            public
                .verify_strict(
                    &bytes[..end],
                    &Signature::from_bytes(bytes[end + 32..].try_into().unwrap()),
                )
                .unwrap();
        }
    }
}

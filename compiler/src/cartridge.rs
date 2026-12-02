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

    let simulation_packed = compress_to_vec(simulation, 6);
    let media_packed = compress_to_vec(media, 3);
    // Match the loader's tradeoff between download size and startup inflate time.
    let saved = media.len().saturating_sub(media_packed.len());
    let (media, expanded_media_size) = if saved >= 64 && saved >= media.len().div_ceil(32) {
        (media_packed.as_slice(), media.len())
    } else {
        (media, 0)
    };
    let total = HEADER_SIZE + card.len() + simulation_packed.len() + media.len() + SIGNATURE_SIZE;
    if total > MAX_CARTRIDGE {
        return Err("Cartridge exceeds 256 MiB");
    }
    let mut bytes = Vec::with_capacity(total);
    bytes.extend(MAGIC_AND_VERSION);
    for size in [
        simulation_packed.len(),
        simulation.len(),
        card.len(),
        expanded_media_size,
    ] {
        bytes.extend((size as u32).to_le_bytes());
    }
    bytes.extend(card);
    bytes.extend(simulation_packed);
    bytes.extend(media);
    let signature = key.sign(&bytes);
    bytes.extend(key.verifying_key().to_bytes());
    bytes.extend(signature.to_bytes());
    Ok(bytes)
}

/// Serialize already compiled sections and write a signed cartridge.
pub fn encode(
    card: &impl serde::Serialize,
    simulation: &impl serde::Serialize,
    media: &impl serde::Serialize,
    key: &SigningKey,
) -> Result<Vec<u8>, String> {
    fn section(value: &impl serde::Serialize) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::new();
        ciborium::into_writer(value, &mut bytes).map_err(|error| error.to_string())?;
        Ok(bytes)
    }
    let (card, simulation, media) = (section(card)?, section(simulation)?, section(media)?);
    seal(&card, &simulation, &media, key).map_err(str::to_owned)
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

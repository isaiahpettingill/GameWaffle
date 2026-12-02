//! Translate Studio's WGSL fragment to the combined-sampler ABI used by SDL.

use super::instruction;
use naga::{
    back::spv,
    valid::{Capabilities, ValidationFlags, Validator},
};
use std::collections::{HashMap, HashSet};

pub fn compile_fragment(source: &str) -> Result<Vec<u8>, String> {
    let module =
        naga::front::wgsl::parse_str(source).map_err(|error| error.emit_to_string(source))?;
    let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&module)
        .map_err(|error| error.emit_to_string(source))?;
    let options = spv::Options {
        flags: spv::WriterFlags::DEBUG,
        ..Default::default()
    };
    let words =
        spv::write_vec(&module, &info, &options, None).map_err(|error| error.to_string())?;
    let combined = combine(words)?;
    Ok(combined.into_iter().flat_map(u32::to_le_bytes).collect())
}

fn combine(words: Vec<u32>) -> Result<Vec<u32>, String> {
    const NAME: u16 = 5;
    const TYPE_SAMPLED_IMAGE: u16 = 27;
    const TYPE_POINTER: u16 = 32;
    const VARIABLE: u16 = 59;
    const LOAD: u16 = 61;
    const DECORATE: u16 = 71;
    const SAMPLED_IMAGE: u16 = 86;
    const BINDING: u32 = 33;
    const SET: u32 = 34;

    let mut instructions = Vec::new();
    let mut rest = &words[5..];
    while let Some(&head) = rest.first() {
        let length = (head >> 16) as usize;
        instructions.push((head as u16, &rest[1..length]));
        rest = &rest[length..];
    }
    let decorations = |kind, value| {
        instructions.iter().filter_map(move |&(op, args)| {
            (op == DECORATE && args.len() == 3 && args[1] == kind && args[2] == value)
                .then(|| args[0])
        })
    };
    let screen: HashSet<_> = decorations(SET, 2).collect();
    let binding = |slot| decorations(BINDING, slot).find(|id| screen.contains(id));
    let Some(image) = binding(0) else {
        return Ok(words);
    };
    let sampler = binding(1).ok_or("Missing screen sampler")?;
    let pointer = instructions
        .iter()
        .find_map(|&(op, args)| (op == VARIABLE && args.get(1) == Some(&image)).then(|| args[0]))
        .ok_or("Missing screen texture")?;
    let texture = instructions
        .iter()
        .find_map(|&(op, args)| (op == TYPE_POINTER && args[0] == pointer).then(|| args[2]))
        .ok_or("Missing screen texture type")?;
    let existing = instructions
        .iter()
        .find_map(|&(op, args)| (op == TYPE_SAMPLED_IMAGE && args[1] == texture).then(|| args[0]));
    let mut next = words[3];
    let sampled = existing.unwrap_or_else(|| {
        next += 1;
        next - 1
    });
    let sampled_pointer = next;
    next += 1;
    let loads: HashMap<_, _> = instructions
        .iter()
        .filter_map(|&(op, args)| {
            (op == LOAD
                && args.len() == 3
                && matches!(args[2], value if value == image || value == sampler))
            .then(|| (args[1], args[2]))
        })
        .collect();
    let removed = |op, args: &[u32]| {
        (matches!(op, NAME | DECORATE) && args.first() == Some(&sampler))
            || op == VARIABLE && args.get(1) == Some(&sampler)
            || op == LOAD && loads.contains_key(&args[1])
            || op == TYPE_SAMPLED_IMAGE && args[0] == sampled
    };
    let mut out = words[..5].to_vec();
    out[3] = next;
    for (op, args) in instructions {
        if removed(op, args) {
            continue;
        }
        if op == VARIABLE && args.get(1) == Some(&image) {
            instruction(&mut out, TYPE_SAMPLED_IMAGE, &[sampled, texture]);
            instruction(&mut out, TYPE_POINTER, &[sampled_pointer, 0, sampled]);
            instruction(&mut out, VARIABLE, &[sampled_pointer, image, 0]);
        } else if op == SAMPLED_IMAGE
            && loads.get(&args[2]) == Some(&image)
            && loads.get(&args[3]) == Some(&sampler)
        {
            instruction(&mut out, LOAD, &[sampled, args[1], image]);
        } else {
            instruction(&mut out, op, args);
        }
    }
    Ok(out)
}

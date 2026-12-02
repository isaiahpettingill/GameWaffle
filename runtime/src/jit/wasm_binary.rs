use super::{Op, Step, integer_wasm, math_pair};

pub(super) fn unsigned(mut value: usize, out: &mut Vec<u8>) {
    while value >= 128 {
        out.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn section(module: &mut Vec<u8>, id: u8, payload: &[u8]) {
    module.push(id);
    unsigned(payload.len(), module);
    module.extend(payload);
}

fn load(body: &mut Vec<u8>, register: u16) {
    body.extend([0x20, 0, 0x2b, 3]); // local.get ptr; f64.load align=8
    unsigned(usize::from(register) * 8, body);
}

fn float_constant(body: &mut Vec<u8>, value: f64) {
    body.push(0x44); // f64.const
    body.extend(value.to_le_bytes());
}

fn checked_store(body: &mut Vec<u8>, dst: u16) {
    // If abs(result) <= MAX is false, return zero and replay in the VM.
    body.extend([0x22, 1, 0x99]);
    float_constant(body, f64::MAX);
    body.extend([0x65, 0x45, 0x04, 0x40, 0x41, 0, 0x0f, 0x0b]);
    body.extend([0x20, 0, 0x20, 1, 0x39, 3]);
    unsigned(usize::from(dst) * 8, body);
}

fn encode_body(steps: &[Step], simd: bool) -> Vec<u8> {
    if steps.first().is_some_and(|step| step.integer()) { return integer_wasm::encode(steps); }
    let vector = simd && steps.windows(2).any(|pair| math_pair(pair).is_some());
    let mut body = if vector { vec![2, 1, 0x7c, 1, 0x7b] } else { vec![1, 1, 0x7c] };
    let mut remaining = steps;
    while let Some((&step, tail)) = remaining.split_first() {
        if vector && let Some(pair) = math_pair(remaining) {
            for [lo, hi] in [pair.lhs, pair.rhs] {
                if hi == lo + 1 {
                    body.extend([0x20, 0, 0xfd, 0, 3]); // v128.load align=8
                    unsigned(usize::from(lo) * 8, &mut body);
                } else {
                    load(&mut body, lo);
                    body.extend([0xfd, 0x14]); // f64x2.splat
                    load(&mut body, hi);
                    body.extend([0xfd, 0x22, 1]); // f64x2.replace_lane 1
                }
            }
            body.extend([0xfd, match pair.op {
                Op::Add => 0xf0, Op::Subtract => 0xf1, Op::Multiply => 0xf2, Op::Divide => unreachable!(),
            }, 0x01, 0x22, 2, 0xfd, 0xec, 0x01]); // vector math; local.tee 2; f64x2.abs
            float_constant(&mut body, f64::MAX);
            body.extend([0xfd, 0x14, 0xfd, 0x4b, 0xfd, 0xc3, 0x01]); // splat; le; i64x2.all_true
            body.extend([0x45, 0x04, 0x40, 0x41, 0, 0x0f, 0x0b]);
            if pair.dst[1] == pair.dst[0] + 1 {
                body.extend([0x20, 0, 0x20, 2, 0xfd, 0x0b, 3]); // v128.store align=8
                unsigned(usize::from(pair.dst[0]) * 8, &mut body);
            } else {
                for (lane, dst) in pair.dst.into_iter().enumerate() {
                    body.extend([0x20, 0, 0x20, 2, 0xfd, 0x21, lane as u8, 0x39, 3]);
                    unsigned(usize::from(dst) * 8, &mut body);
                }
            }
            remaining = &tail[1..];
            continue;
        }
        remaining = tail;
        let dst = match step {
            Step::Real { dst, value } => {
                body.extend([0x20, 0]); // local.get ptr
                float_constant(&mut body, value);
                dst
            }
            Step::Math { dst, lhs, rhs, op } => {
                if matches!(op, Op::Divide) {
                    float_constant(&mut body, 0.0);
                }
                load(&mut body, lhs);
                load(&mut body, rhs);
                body.push(match op {
                    Op::Add => 0xa0,
                    Op::Subtract => 0xa1,
                    Op::Multiply => 0xa2,
                    Op::Divide => 0xa3,
                });
                if matches!(op, Op::Divide) {
                    load(&mut body, rhs);
                    float_constant(&mut body, 0.0);
                    body.extend([0x61, 0x1b]); // f64.eq; select zero when the divisor is zero
                }
                checked_store(&mut body, dst);
                continue;
            }
            _ => unreachable!("mixed kernel types"),
        };
        body.extend([0x39, 3]); // f64.store align=8
        unsigned(usize::from(dst) * 8, &mut body);
    }
    body.extend([0x41, 1, 0x0b]);
    body
}

pub(super) fn encode_module(kernels: &[&[Step]]) -> Vec<u8> {
    encode(kernels, true)
}

pub(super) fn encode(kernels: &[&[Step]], simd: bool) -> Vec<u8> {
    let mut module = b"\0asm\x01\0\0\0".to_vec();
    section(&mut module, 1, &[1, 0x60, 1, 0x7f, 1, 0x7f]); // (i32) -> i32
    section(&mut module, 2, b"\x01\x03env\x06memory\x02\0\0");
    let mut types = Vec::new();
    unsigned(kernels.len(), &mut types);
    types.resize(types.len() + kernels.len(), 0);
    section(&mut module, 3, &types);
    let mut exports = Vec::new();
    let mut code = Vec::new();
    unsigned(kernels.len(), &mut exports);
    unsigned(kernels.len(), &mut code);
    for (index, steps) in kernels.iter().enumerate() {
        let name = format!("k{index}");
        unsigned(name.len(), &mut exports);
        exports.extend(name.bytes());
        exports.push(0);
        unsigned(index, &mut exports);
        let body = encode_body(steps, simd);
        unsigned(body.len(), &mut code);
        code.extend(body);
    }
    section(&mut module, 7, &exports);
    section(&mut module, 10, &code);
    module
}


use super::{ACTOR_SLOT, BUTTONS_SLOT, InputMode, IntOp, SCRATCH_SLOTS, Step, wasm_binary::unsigned};

fn load(slot: u16, body: &mut Vec<u8>) {
    body.extend([0x20, 0, 0x29, 3]); // i64.load
    unsigned(usize::from(slot) * 8, body);
}

fn constant(mut value: i64, body: &mut Vec<u8>) {
    body.push(0x42);
    loop {
        let byte = (value as u8) & 0x7f;
        value >>= 7;
        if (value == 0 && byte & 0x40 == 0) || (value == -1 && byte & 0x40 != 0) {
            body.push(byte);
            break;
        }
        body.push(byte | 0x80);
    }
}

pub(super) fn encode(steps: &[Step]) -> Vec<u8> {
    const TEMP: u8 = 65;
    const JUMP: u8 = SCRATCH_SLOTS as u8 + 2;
    const REJECT_IF: [u8; 6] = [0x04, 0x40, 0x41, 0, 0x0f, 0x0b];
    let mut body = vec![2, JUMP - 1, 0x7e, 1, 0x7f]; // i64 registers and sources; i32 jump flag
    let mut external = [false; SCRATCH_SLOTS - ACTOR_SLOT as usize];
    let mut bind = |slot, body: &mut Vec<u8>| {
        let local = slot as u8 + 2; // parameter 0, plus the overflow temporary
        if !std::mem::replace(&mut external[usize::from(slot - ACTOR_SLOT)], true) {
            load(slot, body);
            body.extend([0x21, local]);
        }
        local
    };
    let mut initialized = [false; 64];
    let mut written = [false; 64];
    for &step in steps {
        let mut init = |reg: u16, body: &mut Vec<u8>| {
            if !std::mem::replace(&mut initialized[reg as usize], true) {
                load(reg, body);
                body.extend([0x21, reg as u8 + 1]);
            }
            reg as u8 + 1
        };
        let dst = match step {
            Step::Integer { dst, value } => {
                constant(value, &mut body);
                dst
            }
            Step::External { dst, slot } => {
                let source = bind(slot, &mut body);
                body.extend([0x20, source]);
                dst
            }
            Step::Input { dst, mask, mode } => {
                let buttons = bind(BUTTONS_SLOT, &mut body);
                let mut test = |mask: i64, clear: bool| {
                    body.extend([0x20, buttons]);
                    constant(mask, &mut body);
                    body.extend([0x83, 0x50]); // i64.and; i64.eqz
                    if !clear {
                        body.push(0x45);
                    }
                };
                test(i64::from(mask), matches!(mode, InputMode::Released));
                if !matches!(mode, InputMode::Held) {
                    test(i64::from(mask) << 8, matches!(mode, InputMode::Pressed));
                    body.push(0x71); // i32.and
                }
                body.push(0xad); // i64.extend_i32_u
                dst
            }
            Step::Guard { test } | Step::Branch { test } => {
                let test = init(test, &mut body);
                body.extend([0x20, test, 0x50]);
                if matches!(step, Step::Guard { .. }) {
                    body.extend(REJECT_IF);
                } else {
                    body.extend([0x21, JUMP]);
                }
                continue;
            }
            Step::IntMath { dst, lhs, rhs, op } => {
                let lhs = init(lhs, &mut body);
                let rhs = if op.unary() {
                    lhs
                } else {
                    init(rhs, &mut body)
                };
                if matches!(op, IntOp::Multiply) {
                    // A signed 32x32 product always fits in i64. Wider
                    // operands go back to the exact interpreter.
                    for reg in [lhs, rhs] {
                        body.extend([0x20, reg, 0x20, reg, 0xa7, 0xac, 0x52]);
                        body.extend(REJECT_IF);
                    }
                }
                body.extend([0x20, lhs]);
                if !op.unary() {
                    body.extend([0x20, rhs]);
                }
                match op {
                    IntOp::Add | IntOp::Subtract => {
                        let add = matches!(op, IntOp::Add);
                        body.extend([if add { 0x7c } else { 0x7d }, 0x21, TEMP]);
                        // Overflow when add flips both signs, or sub flips
                        // the left sign with different input signs.
                        body.extend([
                            0x20,
                            lhs,
                            0x20,
                            TEMP,
                            0x85,
                            0x20,
                            rhs,
                            0x20,
                            if add { TEMP } else { lhs },
                            0x85,
                            0x83,
                            0x42,
                            0,
                            0x53,
                        ]);
                        body.extend(REJECT_IF);
                        body.extend([0x20, TEMP]);
                    }
                    IntOp::Multiply => body.push(0x7e),
                    IntOp::And => body.push(0x83),
                    IntOp::Or => body.push(0x84),
                    IntOp::Xor => body.push(0x85),
                    IntOp::Not => body.extend([0x42, 0x7f, 0x85]),
                    IntOp::Copy => {}
                    IntOp::All | IntOp::Any => {
                        // The two i64 inputs are already on the stack. Save
                        // the right value so each truth test uses i64.eqz.
                        body.extend([
                            0x21,
                            TEMP,
                            0x50,
                            0x45,
                            0x20,
                            TEMP,
                            0x50,
                            0x45,
                            if matches!(op, IntOp::All) { 0x71 } else { 0x72 },
                            0xad,
                        ]);
                    }
                    IntOp::IsZero => body.extend([0x50, 0xad]),
                    _ => body.extend([
                        match op {
                            IntOp::Eq => 0x51,
                            IntOp::Ne => 0x52,
                            IntOp::Lt => 0x53,
                            IntOp::Le => 0x57,
                            IntOp::Gt => 0x55,
                            IntOp::Ge => 0x59,
                            _ => unreachable!(),
                        },
                        0xad,
                    ]), // i64.extend_i32_u
                }
                dst
            }
            _ => unreachable!("mixed kernel types"),
        };
        body.extend([0x21, dst as u8 + 1]);
        initialized[dst as usize] = true;
        written[dst as usize] = true;
    }
    for (reg, _) in written
        .into_iter()
        .enumerate()
        .filter(|(_, written)| *written)
    {
        body.extend([0x20, 0, 0x20, reg as u8 + 1, 0x37, 3]); // i64.store
        unsigned(reg * 8, &mut body);
    }
    body.extend([0x41, 1, 0x20, JUMP, 0x6a, 0x0b]); // exit = 1 + jump flag
    body
}

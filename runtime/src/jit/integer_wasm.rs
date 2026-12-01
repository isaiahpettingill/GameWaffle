use super::{IntOp, Step, backend::unsigned};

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
    const REJECT_IF: [u8; 6] = [0x04, 0x40, 0x41, 0, 0x0f, 0x0b];
    let mut body = vec![1, 65, 0x7e]; // i64 locals for registers and an overflow temporary
    let mut initialized = [false; 64];
    let mut written = [false; 64];
    for &step in steps {
        let mut init = |reg: u16, body: &mut Vec<u8>| {
            if !std::mem::replace(&mut initialized[reg as usize], true) {
                body.extend([0x20, 0, 0x29, 3]); // i64.load
                unsigned(usize::from(reg) * 8, body);
                body.extend([0x21, reg as u8 + 1]);
            }
            reg as u8 + 1
        };
        let dst = match step {
            Step::Integer { dst, value } => {
                constant(value, &mut body);
                dst
            }
            Step::Guard { test } => {
                let test = init(test, &mut body);
                body.extend([0x20, test, 0x50]); // reject if zero
                body.extend(REJECT_IF);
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
    body.extend([0x41, 1, 0x0b]);
    body
}

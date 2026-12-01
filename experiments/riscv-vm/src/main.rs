use cranelift_codegen::{
    Context,
    ir::{AbiParam, InstBuilder, MemFlagsData, Signature, Value, condcodes::IntCC, types::*},
    isa, settings,
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use serde_json::Value as Json;
use std::{env, fs, path::Path};

mod elf;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Integer,
    Real,
}

fn field(value: &Json) -> Result<Kind, String> {
    match (
        value["scope"].as_str(),
        value["get"].as_str().or(value["name"].as_str()),
    ) {
        (Some("global"), Some("total")) => Ok(Kind::Integer),
        (Some("global_real"), Some("total")) => Ok(Kind::Real),
        _ => Err("Experiment supports global.total and global_real.total only".into()),
    }
}

struct Lower<'a> {
    b: FunctionBuilder<'a>,
    state: Value,
    host: Value,
    host_signature: cranelift_codegen::ir::SigRef,
    integer: cranelift_frontend::Variable,
    real: cranelift_frontend::Variable,
}

impl Lower<'_> {
    fn expression(&mut self, value: &Json) -> Result<(Value, Kind), String> {
        if let Some(n) = value.as_i64() {
            return Ok((self.b.ins().iconst(I64, n), Kind::Integer));
        }
        if let Some(n) = value["real"].as_f64().filter(|n| n.is_finite()) {
            return Ok((self.b.ins().f64const(n), Kind::Real));
        }
        if value["get"].is_string() {
            let kind = field(value)?;
            let var = if kind == Kind::Integer {
                self.integer
            } else {
                self.real
            };
            return Ok((self.b.use_var(var), kind));
        }
        if let Some(op) = value["calc"].as_str() {
            let (lhs, kind) = self.expression(&value["left"])?;
            let (rhs, right) = self.expression(&value["right"])?;
            if kind != right {
                return Err("Mixed arithmetic is not lowered".into());
            }
            return Ok((self.arithmetic(op, lhs, rhs, kind)?, kind));
        }
        Err("Unsupported AOT expression".into())
    }

    fn arithmetic(
        &mut self,
        op: &str,
        lhs: Value,
        rhs: Value,
        kind: Kind,
    ) -> Result<Value, String> {
        // Returning a trap rather than wrapping is essential when this backend
        // cannot represent the interpreter's BigInt result or a nonfinite real.
        let result = match (kind, op) {
            (Kind::Integer, "add") | (Kind::Integer, "subtract") => {
                let (result, p, q) = if op == "add" {
                    let result = self.b.ins().iadd(lhs, rhs);
                    let p = self.b.ins().bxor(lhs, result);
                    let q = self.b.ins().bxor(rhs, result);
                    (result, p, q)
                } else {
                    let result = self.b.ins().isub(lhs, rhs);
                    let p = self.b.ins().bxor(lhs, rhs);
                    let q = self.b.ins().bxor(lhs, result);
                    (result, p, q)
                };
                let sign = self.b.ins().band(p, q);
                let overflow = self.b.ins().icmp_imm_s(IntCC::SignedLessThan, sign, 0);
                self.b
                    .ins()
                    .trapnz(overflow, cranelift_codegen::ir::TrapCode::INTEGER_OVERFLOW);
                result
            }
            (Kind::Real, "add") | (Kind::Real, "subtract") | (Kind::Real, "multiply") => {
                let result = match op {
                    "add" => self.b.ins().fadd(lhs, rhs),
                    "subtract" => self.b.ins().fsub(lhs, rhs),
                    _ => self.b.ins().fmul(lhs, rhs),
                };
                let magnitude = self.b.ins().fabs(result);
                let max = self.b.ins().f64const(f64::MAX);
                let finite = self.b.ins().fcmp(
                    cranelift_codegen::ir::condcodes::FloatCC::LessThanOrEqual,
                    magnitude,
                    max,
                );
                self.b
                    .ins()
                    .trapz(finite, cranelift_codegen::ir::TrapCode::user(1).unwrap());
                result
            }
            _ => return Err(format!("Unsupported AOT arithmetic: {op}")),
        };
        Ok(result)
    }

    fn sequence(&mut self, statements: &Json) -> Result<(), String> {
        for statement in statements.as_array().ok_or("Expected a statement list")? {
            match statement["op"].as_str() {
                Some("set" | "change") => {
                    let kind = field(statement)?;
                    let (value, actual) = self.expression(&statement["value"])?;
                    if kind != actual {
                        return Err("Incompatible global assignment".into());
                    }
                    let var = if kind == Kind::Integer {
                        self.integer
                    } else {
                        self.real
                    };
                    let updated = if statement["op"] == "change" {
                        let old = self.b.use_var(var);
                        self.arithmetic("add", old, value, kind)?
                    } else {
                        value
                    };
                    self.b.def_var(var, updated);
                }
                Some("repeat") => {
                    let count = statement["times"]
                        .as_i64()
                        .filter(|n| (0..=1024).contains(n))
                        .ok_or("Use a literal repeat count 0–1024")?;
                    let head = self.b.create_block();
                    let body = self.b.create_block();
                    let end = self.b.create_block();
                    let counter = self.b.append_block_param(head, I64);
                    let n = self.b.ins().iconst(I64, count);
                    self.b.ins().jump(head, &[n.into()]);
                    self.b.switch_to_block(head);
                    let more = self
                        .b
                        .ins()
                        .icmp_imm_s(IntCC::SignedGreaterThan, counter, 0);
                    self.b.ins().brif(more, body, &[], end, &[]);
                    self.b.switch_to_block(body);
                    self.b.seal_block(body);
                    self.sequence(&statement["body"])?;
                    let next = self.b.ins().iadd_imm_s(counter, -1);
                    self.b.ins().jump(head, &[next.into()]);
                    self.b.seal_block(head);
                    self.b.switch_to_block(end);
                    self.b.seal_block(end);
                }
                Some("if")
                    if statement["condition"]["action"] == "a"
                        && statement["otherwise"].is_null() =>
                {
                    let query = self.b.ins().iconst(I64, 16);
                    let call = self
                        .b
                        .ins()
                        .call_indirect(self.host_signature, self.host, &[query]);
                    let active = self.b.inst_results(call)[0];
                    let body = self.b.create_block();
                    let end = self.b.create_block();
                    self.b.ins().brif(active, body, &[], end, &[]);
                    self.b.switch_to_block(body);
                    self.b.seal_block(body);
                    self.sequence(&statement["body"])?;
                    self.b.ins().jump(end, &[]);
                    self.b.switch_to_block(end);
                    self.b.seal_block(end);
                }
                _ => return Err(format!("Unsupported AOT statement: {}", statement["op"])),
            }
        }
        Ok(())
    }
}

fn compile(statements: &Json, output: &Path) -> Result<(), Box<dyn std::error::Error>> {
    use cranelift_codegen::settings::Configurable;
    let mut flags = settings::builder();
    flags.set("opt_level", "speed")?;
    let triple = "riscv64-unknown-linux-gnu"
        .parse()
        .expect("valid RV64 target triple");
    let target = isa::lookup(triple)?.finish(settings::Flags::new(flags))?;
    let mut signature = Signature::new(target.default_call_conv());
    signature
        .params
        .extend([AbiParam::new(I64), AbiParam::new(I64)]);
    let mut code = Context::new();
    code.func.signature = signature;
    let mut ctx = FunctionBuilderContext::new();
    let mut b = FunctionBuilder::new(&mut code.func, &mut ctx);
    let entry = b.create_block();
    b.append_block_params_for_function_params(entry);
    b.switch_to_block(entry);
    b.seal_block(entry);
    let [state, host] = <[Value; 2]>::try_from(b.block_params(entry))?;
    let mut signature = Signature::new(target.default_call_conv());
    signature.params.push(AbiParam::new(I64));
    signature.returns.push(AbiParam::new(I64));
    let host_signature = b.import_signature(signature);
    let integer = b.declare_var(I64);
    let real = b.declare_var(F64);
    let load = b.ins().load(I64, MemFlagsData::trusted(), state, 0);
    b.def_var(integer, load);
    let load = b.ins().load(F64, MemFlagsData::trusted(), state, 8);
    b.def_var(real, load);
    let mut lower = Lower {
        b,
        state,
        host,
        host_signature,
        integer,
        real,
    };
    lower.sequence(statements)?;
    let integer = lower.b.use_var(integer);
    let real = lower.b.use_var(real);
    lower
        .b
        .ins()
        .store(MemFlagsData::trusted(), integer, lower.state, 0);
    lower
        .b
        .ins()
        .store(MemFlagsData::trusted(), real, lower.state, 8);
    lower.b.ins().return_(&[]);
    lower.b.finalize(target.frontend_config());
    let compiled = code
        .compile(target.as_ref(), &mut Default::default())
        .map_err(|error| format!("{error:?}"))?;
    if !compiled.buffer.relocs().is_empty() {
        return Err("AOT experiment cannot link external relocations".into());
    }
    fs::write(output, elf::image(compiled.code_buffer())?)?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().collect();
    if args.len() != 3 {
        return Err("Usage: gamewaffle-riscv-aot AST.json OUTPUT.elf".into());
    }
    let source: Json = serde_json::from_slice(&fs::read(&args[1])?)?;
    let events = source["events"]
        .as_object()
        .ok_or("Expected a parsed WaffleScript unit")?;
    let plain = |name: &str| {
        source[name].is_null()
            || source[name]
                .as_object()
                .is_some_and(|entries| entries.is_empty())
            || source[name]
                .as_array()
                .is_some_and(|entries| entries.is_empty())
    };
    if events.len() != 1
        || !events.contains_key("tick")
        || ![
            "routines",
            "imports",
            "types",
            "declarations",
            "constants",
            "collections",
        ]
        .into_iter()
        .all(plain)
    {
        return Err("The experimental backend accepts one self-contained on tick handler".into());
    }
    compile(&events["tick"], Path::new(&args[2]))
}

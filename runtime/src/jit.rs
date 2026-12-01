use std::{cell::{Cell, OnceCell}, collections::HashMap, rc::Rc};

#[cfg(target_arch = "wasm32")]
mod integer_wasm;

pub const ACTOR_SLOT: u16 = 64;
pub const BUTTONS_SLOT: u16 = 65;
pub const VARIABLE_BASE: u16 = 66;
pub const VARIABLE_SLOTS: usize = 12;
pub const SCRATCH_SLOTS: usize = VARIABLE_BASE as usize + VARIABLE_SLOTS;
pub type Scratch = [u64; SCRATCH_SLOTS];

pub const SUPPORTED: bool = cfg!(any(
    target_arch = "wasm32",
    all(any(target_arch = "x86_64", target_arch = "aarch64"),
        any(target_os = "linux", target_os = "macos", target_os = "windows")),
));

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Add,
    Subtract,
    Multiply,
    Divide,
}

impl Op {
    pub fn from_bytecode(op: u16) -> Option<Self> {
        match op {
            0 => Some(Self::Add),
            1 => Some(Self::Subtract),
            2 => Some(Self::Multiply),
            3 => Some(Self::Divide),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
pub enum IntOp {
    Add, Subtract, Multiply, And, Or, Xor, Not, Copy,
    Eq, Lt, Le, Ne, Gt, Ge, All, Any, IsZero,
}

impl IntOp {
    pub fn from_bytecode(op: u16) -> Option<Self> {
        Some(match op {
            0 => Self::Add, 1 => Self::Subtract, 2 => Self::Multiply,
            5 => Self::Eq, 6 => Self::Lt, 7 => Self::Le,
            8 => Self::All, 9 => Self::Any, 10 => Self::IsZero,
            11 => Self::Ne, 12 => Self::Gt, 13 => Self::Ge,
            34 => Self::And, 35 => Self::Or, 36 => Self::Xor,
            37 => Self::Not, 41 => Self::Copy,
            _ => return None,
        })
    }

    pub fn unary(self) -> bool { matches!(self, Self::Not | Self::Copy | Self::IsZero) }
}

#[derive(Clone, Copy)]
pub enum Step {
    Real {
        dst: u16,
        value: f64,
    },
    Math {
        dst: u16,
        lhs: u16,
        rhs: u16,
        op: Op,
    },
    Integer { dst: u16, value: i64 },
    IntMath { dst: u16, lhs: u16, rhs: u16, op: IntOp },
    External { dst: u16, slot: u16 },
    Input { dst: u16, mask: u8, mode: InputMode },
    Guard { test: u16 },
    Branch { test: u16 },
}

#[derive(Clone, Copy)]
pub enum InputMode { Held, Pressed, Released }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit { Fallback, Next, Jump }

impl Exit {
    fn from_code(code: i32) -> Self {
        match code { 1 => Self::Next, 2 => Self::Jump, _ => Self::Fallback }
    }
}

impl Step {
    fn integer(self) -> bool { !matches!(self, Self::Real { .. } | Self::Math { .. }) }
}

#[derive(Clone, Copy)]
struct MathPair {
    dst: [u16; 2],
    lhs: [u16; 2],
    rhs: [u16; 2],
    op: Op,
}

fn math_pair(steps: &[Step]) -> Option<MathPair> {
    let [Step::Math { dst: a, lhs: l0, rhs: r0, op },
         Step::Math { dst: b, lhs: l1, rhs: r1, op: next }, ..] = *steps else { return None; };
    // Both lanes read before either writes. Preserve the sequential result and
    // leave division scalar because it has a language-specific zero divisor rule.
    (op == next && op != Op::Divide && a != b && a != l1 && a != r1)
        .then_some(MathPair { dst: [a, b], lhs: [l0, l1], rhs: [r0, r1], op })
}

pub struct Region {
    pub steps: Box<[Step]>,
    pub inputs: Box<[u16]>,
    pub outputs: Box<[u16]>,
    hits: Cell<u8>,
    signature: Vec<[u64; 2]>,
    compiled: OnceCell<Option<Rc<backend::Code>>>,
}

#[derive(Default)]
pub struct Cache {
    kernels: HashMap<Vec<[u64; 2]>, Rc<backend::Code>>,
    compile_available: bool,
}

impl Cache {
    pub fn begin_tick(&mut self) {
        self.compile_available = true;
    }
}

impl Region {
    pub fn integer(&self) -> bool { self.steps[0].integer() }

    pub fn new(steps: Vec<Step>, inputs: Vec<u16>, outputs: Vec<u16>) -> Self {
        let signature = steps.iter().map(|step| match *step {
            Step::Real { dst, value } => [u64::from(dst), value.to_bits()],
            Step::Math { dst, lhs, rhs, op } => [u64::from(dst) | 1 << 16,
                u64::from(lhs) | u64::from(rhs) << 16 | (op as u64) << 32],
            Step::Integer { dst, value } => [u64::from(dst) | 2 << 16, value as u64],
            Step::IntMath { dst, lhs, rhs, op } => [u64::from(dst) | 3 << 16,
                u64::from(lhs) | u64::from(rhs) << 16 | (op as u64) << 32],
            Step::Guard { test } => [u64::from(test) | 4 << 16, 0],
            Step::External { dst, slot } => [u64::from(dst) | 5 << 16, u64::from(slot)],
            Step::Input { dst, mask, mode } => [u64::from(dst) | 6 << 16, u64::from(mask) | (mode as u64) << 8],
            Step::Branch { test } => [u64::from(test) | 7 << 16, 0],
        }).collect();
        Self {
            steps: steps.into_boxed_slice(),
            inputs: inputs.into_boxed_slice(),
            outputs: outputs.into_boxed_slice(),
            hits: Cell::new(0),
            signature,
            compiled: OnceCell::new(),
        }
    }

    fn compile_cached(&self, cache: &mut Cache) {
        if let Some(code) = cache.kernels.get(&self.signature) {
            let _ = self.compiled.set(Some(Rc::clone(code)));
        } else {
            let compiled = backend::Code::compile(&self.steps).map(Rc::new);
            if let Some(code) = &compiled && cache.kernels.len() < 256 {
                cache.kernels.insert(self.signature.clone(), Rc::clone(code));
            }
            let _ = self.compiled.set(compiled);
        }
    }

    pub fn run(&self, registers: &mut Scratch, cache: &mut Cache) -> Exit {
        if let Some(compiled) = self.compiled.get() {
            return compiled.as_ref().map_or(Exit::Fallback, |code| code.run(registers));
        }
        const HOT: u8 = 24;
        let hits = self.hits.get();
        if hits < HOT {
            self.hits.set(hits + 1);
            return Exit::Fallback;
        }
        if cache.kernels.contains_key(&self.signature) || std::mem::take(&mut cache.compile_available) {
            self.compile_cached(cache);
        }
        self.compiled.get().and_then(Option::as_ref)
            .map_or(Exit::Fallback, |code| code.run(registers))
    }
}

const STARTUP_REGIONS: usize = 256;
const STARTUP_STEPS: usize = 8192;

pub fn warm_start<'a>(regions: impl Iterator<Item = &'a Region> + Clone, _aot: &[u8]) -> Cache {
    let mut cache = Cache::default();
    if !SUPPORTED { return cache; }
    #[cfg(target_arch = "wasm32")]
    if !_aot.is_empty() && use_precompiled(_aot, regions.clone()) {
        return cache;
    }
    let mut consumed = 0;
    let plan = regions.take(STARTUP_REGIONS).take_while(|region| {
        consumed += region.steps.len();
        consumed <= STARTUP_STEPS
    });
    let (kernels, plan) = ordered_kernels(plan);
    if let Some(codes) = backend::Code::compile_batch(&kernels) {
        let codes: Vec<_> = codes.into_iter().map(Rc::new).collect();
        for (region, index) in plan {
            let code = &codes[index];
            cache.kernels.entry(region.signature.clone()).or_insert_with(|| Rc::clone(code));
            let _ = region.compiled.set(Some(Rc::clone(code)));
        }
    }
    cache
}

fn ordered_kernels<'a>(regions: impl Iterator<Item = &'a Region>) -> (Vec<&'a [Step]>, Vec<(&'a Region, usize)>) {
    let mut indices = HashMap::new();
    let mut kernels = Vec::new();
    let plan = regions.map(|region| {
        let index = *indices.entry(region.signature.as_slice()).or_insert_with(|| {
            let index = kernels.len();
            kernels.push(region.steps.as_ref());
            index
        });
        (region, index)
    }).collect();
    (kernels, plan)
}

#[cfg(target_arch = "wasm32")]
pub fn precompile<'a>(regions: impl Iterator<Item = &'a Region>) -> Vec<u8> {
    let (kernels, _) = ordered_kernels(regions);
    if kernels.is_empty() { Vec::new() } else { backend::encode_module(&kernels) }
}

#[cfg(target_arch = "wasm32")]
fn use_precompiled<'a>(module: &[u8], regions: impl Iterator<Item = &'a Region>) -> bool {
    let (kernels, plan) = ordered_kernels(regions);
    let Some(codes) = backend::Code::install(module, kernels.len()) else { return false; };
    let codes: Vec<_> = codes.into_iter().map(Rc::new).collect();
    for (region, index) in plan {
        let _ = region.compiled.set(Some(Rc::clone(&codes[index])));
    }
    true
}

#[cfg(all(
    any(target_arch = "x86_64", target_arch = "aarch64"),
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
mod backend {
    use super::{ACTOR_SLOT, BUTTONS_SLOT, Exit, InputMode, IntOp, Op, SCRATCH_SLOTS, Scratch, Step, math_pair};
    use cranelift_codegen::ir::{
        AbiParam, Function, InstBuilder, MemFlagsData, UserFuncName, condcodes::{FloatCC, IntCC}, types,
    };
    use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
    use cranelift_jit::{JITBuilder, JITModule};
    use cranelift_module::{FuncId, Module, default_libcall_names};
    use std::rc::Rc;

    type Run = unsafe extern "C" fn(*mut u64) -> i32;

    struct ModuleMemory(Option<JITModule>);

    impl Drop for ModuleMemory {
        fn drop(&mut self) {
            if let Some(module) = self.0.take() {
                // No callable code survives the final owner of this module.
                unsafe { module.free_memory() };
            }
        }
    }

    pub struct Code {
        run: Run,
        _memory: Rc<ModuleMemory>,
    }

    impl Code {
        pub fn compile(steps: &[Step]) -> Option<Self> {
            Self::compile_batch(&[steps])?.pop()
        }

        pub fn compile_batch(kernels: &[&[Step]]) -> Option<Vec<Self>> {
            if kernels.is_empty() { return Some(Vec::new()); }
            let jit = JITBuilder::with_flags(&[("opt_level", "speed")], default_libcall_names()).ok()?;
            let mut memory = ModuleMemory(Some(JITModule::new(jit)));
            let module = memory.0.as_mut()?;
            let ids: Vec<_> = kernels.iter().map(|steps| Self::define_kernel(module, steps)).collect::<Option<_>>()?;
            module.finalize_definitions().ok()?;
            let memory = Rc::new(memory);
            Some(ids.into_iter().map(|id| {
                let pointer = memory.0.as_ref().unwrap().get_finalized_function(id);
                let run = unsafe { std::mem::transmute::<*const u8, Run>(pointer) };
                Self { run, _memory: Rc::clone(&memory) }
            }).collect())
        }

        fn define_kernel(module: &mut JITModule, steps: &[Step]) -> Option<FuncId> {
            let mut signature = module.make_signature();
            signature
                .params
                .push(AbiParam::new(module.target_config().pointer_type()));
            signature.returns.push(AbiParam::new(types::I32));
            let id = module.declare_anonymous_function(&signature).ok()?;
            let mut context = module.make_context();
            context.func =
                Function::with_name_signature(UserFuncName::user(0, id.as_u32()), signature);
            let mut builder_context = FunctionBuilderContext::new();
            let mut builder = FunctionBuilder::new(&mut context.func, &mut builder_context);
            let entry = builder.create_block();
            builder.append_block_params_for_function_params(entry);
            builder.switch_to_block(entry);
            builder.seal_block(entry);
            let memory = builder.block_params(entry)[0];
            if steps.first()?.integer() {
                build_integer(&mut builder, memory, steps);
                builder.finalize(module.target_config());
                module.define_function(id, &mut context).ok()?;
                return Some(id);
            }
            let mut values = [None; 64];
            let mut valid = builder.ins().iconst(types::I8, 1);
            let limit = builder.ins().f64const(f64::MAX);
            let mut remaining = steps;
            while let Some((&step, tail)) = remaining.split_first() {
                if let Some(pair) = math_pair(remaining) {
                    let mut vector = |lanes: [u16; 2]| {
                        if lanes[1] == lanes[0] + 1 && lanes.iter().all(|lane| values[*lane as usize].is_none()) {
                            return builder.ins().load(types::F64X2, MemFlagsData::new().with_notrap(), memory, i32::from(lanes[0]) * 8);
                        }
                        let [lo, hi] = lanes.map(|reg| *values[reg as usize].get_or_insert_with(|| {
                            builder.ins().load(types::F64, MemFlagsData::trusted(), memory, i32::from(reg) * 8)
                        }));
                        let splat = builder.ins().splat(types::F64X2, lo);
                        builder.ins().insertlane(splat, hi, 1u8)
                    };
                    let lhs = vector(pair.lhs);
                    let rhs = vector(pair.rhs);
                    let result = match pair.op {
                        Op::Add => builder.ins().fadd(lhs, rhs),
                        Op::Subtract => builder.ins().fsub(lhs, rhs),
                        Op::Multiply => builder.ins().fmul(lhs, rhs),
                        Op::Divide => unreachable!(),
                    };
                    for (lane, dst) in pair.dst.into_iter().enumerate() {
                        let value = builder.ins().extractlane(result, lane as u8);
                        let magnitude = builder.ins().fabs(value);
                        let finite = builder.ins().fcmp(FloatCC::LessThanOrEqual, magnitude, limit);
                        valid = builder.ins().band(valid, finite);
                        values[dst as usize] = Some(value);
                    }
                    remaining = &tail[1..];
                    continue;
                }
                remaining = tail;
                let (dst, result) = match step {
                    Step::Real { dst, value } => (dst, builder.ins().f64const(value)),
                    Step::Math { dst, lhs, rhs, op } => {
                        let mut read = |reg: u16| {
                            *values[reg as usize].get_or_insert_with(|| {
                                builder.ins().load(
                                    types::F64,
                                    MemFlagsData::trusted(),
                                    memory,
                                    i32::from(reg) * 8,
                                )
                            })
                        };
                        let lhs = read(lhs);
                        let rhs = read(rhs);
                        let result = match op {
                            Op::Add => builder.ins().fadd(lhs, rhs),
                            Op::Subtract => builder.ins().fsub(lhs, rhs),
                            Op::Multiply => builder.ins().fmul(lhs, rhs),
                            Op::Divide => {
                                let zero = builder.ins().f64const(0.0);
                                let zero_divisor = builder.ins().fcmp(FloatCC::Equal, rhs, zero);
                                let quotient = builder.ins().fdiv(lhs, rhs);
                                builder.ins().select(zero_divisor, zero, quotient)
                            }
                        };
                        let magnitude = builder.ins().fabs(result);
                        let finite = builder
                            .ins()
                            .fcmp(FloatCC::LessThanOrEqual, magnitude, limit);
                        valid = builder.ins().band(valid, finite);
                        (dst, result)
                    }
                    _ => unreachable!("mixed kernel types"),
                };
                values[dst as usize] = Some(result);
            }
            let mut written = [false; 64];
            for &step in steps.iter().rev() {
                let (Step::Real { dst, .. } | Step::Math { dst, .. }) = step else { unreachable!() };
                if !std::mem::replace(&mut written[dst as usize], true) {
                    builder.ins().store(
                        MemFlagsData::trusted(),
                        values[dst as usize]?,
                        memory,
                        i32::from(dst) * 8,
                    );
                }
            }
            let valid = builder.ins().uextend(types::I32, valid);
            builder.ins().return_(&[valid]);
            builder.finalize(module.target_config());
            module.define_function(id, &mut context).ok()?;
            Some(id)
        }

        pub fn run(&self, registers: &mut Scratch) -> Exit {
            // The kernel only accesses validated scratch slots.
            Exit::from_code(unsafe { (self.run)(registers.as_mut_ptr()) })
        }
    }

    fn build_integer(builder: &mut FunctionBuilder<'_>, memory: cranelift_codegen::ir::Value, steps: &[Step]) {
        let mut values = [None; 64];
        let mut written = [false; 64];
        let mut valid = builder.ins().iconst(types::I8, 1);
        let mut outcome = builder.ins().iconst(types::I32, 1);
        let mut external = [None; SCRATCH_SLOTS - ACTOR_SLOT as usize];
        for &step in steps {
            let mut read = |reg: u16| *values[reg as usize].get_or_insert_with(|| {
                builder.ins().load(types::I64, MemFlagsData::trusted(), memory, i32::from(reg) * 8)
            });
            let (dst, value) = match step {
                Step::Integer { dst, value } => (dst, builder.ins().iconst(types::I64, value)),
                Step::External { dst, slot } => {
                    let value = *external[usize::from(slot - ACTOR_SLOT)].get_or_insert_with(||
                        builder.ins().load(types::I64, MemFlagsData::trusted(), memory, i32::from(slot) * 8));
                    (dst, value)
                }
                Step::Input { dst, mask, mode } => {
                    let bits = *external[usize::from(BUTTONS_SLOT - ACTOR_SLOT)].get_or_insert_with(||
                        builder.ins().load(types::I64, MemFlagsData::trusted(), memory, i32::from(BUTTONS_SLOT) * 8));
                    let now = builder.ins().band_imm_u(bits, i64::from(mask));
                    let now = builder.ins().icmp_imm_u(IntCC::NotEqual, now, 0);
                    let value = match mode {
                        InputMode::Held => now,
                        InputMode::Pressed | InputMode::Released => {
                            let before = builder.ins().band_imm_u(bits, i64::from(mask) << 8);
                            let before = builder.ins().icmp_imm_u(IntCC::NotEqual, before, 0);
                            if matches!(mode, InputMode::Pressed) {
                                let clear = builder.ins().bxor_imm_u(before, 1);
                                builder.ins().band(now, clear)
                            } else {
                                let clear = builder.ins().bxor_imm_u(now, 1);
                                builder.ins().band(before, clear)
                            }
                        }
                    };
                    (dst, builder.ins().uextend(types::I64, value))
                }
                Step::Guard { test } | Step::Branch { test } => {
                    let value = read(test);
                    let passes = builder.ins().icmp_imm_u(IntCC::NotEqual, value, 0);
                    if matches!(step, Step::Guard { .. }) {
                        valid = builder.ins().band(valid, passes);
                    } else {
                        let jump = builder.ins().iconst(types::I32, 2);
                        outcome = builder.ins().select(passes, outcome, jump);
                    }
                    continue;
                }
                Step::IntMath { dst, lhs, rhs, op } => {
                    let lhs = read(lhs);
                    let rhs = if op.unary() { lhs } else { read(rhs) };
                    let value = match op {
                        IntOp::Add | IntOp::Subtract | IntOp::Multiply => {
                            let (result, overflow) = match op {
                                IntOp::Add => builder.ins().sadd_overflow(lhs, rhs),
                                IntOp::Subtract => builder.ins().ssub_overflow(lhs, rhs),
                                _ => builder.ins().smul_overflow(lhs, rhs),
                            };
                            let fits = builder.ins().icmp_imm_u(IntCC::Equal, overflow, 0);
                            valid = builder.ins().band(valid, fits);
                            result
                        }
                        IntOp::And => builder.ins().band(lhs, rhs),
                        IntOp::Or => builder.ins().bor(lhs, rhs),
                        IntOp::Xor => builder.ins().bxor(lhs, rhs),
                        IntOp::Not => builder.ins().bnot(lhs),
                        IntOp::Copy => lhs,
                        IntOp::All | IntOp::Any | IntOp::IsZero => {
                            let truth = if matches!(op, IntOp::IsZero) {
                                builder.ins().icmp_imm_u(IntCC::Equal, lhs, 0)
                            } else {
                                let lhs = builder.ins().icmp_imm_u(IntCC::NotEqual, lhs, 0);
                                let rhs = builder.ins().icmp_imm_u(IntCC::NotEqual, rhs, 0);
                                if matches!(op, IntOp::All) { builder.ins().band(lhs, rhs) }
                                else { builder.ins().bor(lhs, rhs) }
                            };
                            builder.ins().uextend(types::I64, truth)
                        }
                        _ => {
                            let cc = match op {
                                IntOp::Eq => IntCC::Equal, IntOp::Ne => IntCC::NotEqual,
                                IntOp::Lt => IntCC::SignedLessThan, IntOp::Le => IntCC::SignedLessThanOrEqual,
                                IntOp::Gt => IntCC::SignedGreaterThan, IntOp::Ge => IntCC::SignedGreaterThanOrEqual,
                                _ => unreachable!(),
                            };
                            let flag = builder.ins().icmp(cc, lhs, rhs);
                            builder.ins().uextend(types::I64, flag)
                        }
                    };
                    (dst, value)
                }
                _ => unreachable!("mixed kernel types"),
            };
            values[dst as usize] = Some(value);
            written[dst as usize] = true;
        }
        for (reg, value) in values.into_iter().enumerate().filter(|(reg, _)| written[*reg]) {
            builder.ins().store(MemFlagsData::trusted(), value.unwrap(), memory, reg as i32 * 8);
        }
        let fail = builder.ins().iconst(types::I32, 0);
        let outcome = builder.ins().select(valid, outcome, fail);
        builder.ins().return_(&[outcome]);
    }
}

#[cfg(target_arch = "wasm32")]
mod backend {
    use super::{Exit, Op, Scratch, Step, integer_wasm, math_pair};
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(inline_js = r#"
const availableSlots = new WeakMap();
export function waffleInstallKernels(code, memory, table, count) {
    const allocated = [];
    try {
        const kernel = new WebAssembly.Instance(new WebAssembly.Module(code), {env: {memory}});
        if (Object.keys(kernel.exports).length !== count) return new Uint32Array();
        const functions = Array.from({length: count}, (_, i) => kernel.exports['k'+i]);
        if (functions.some(fn => typeof fn !== 'function')) return new Uint32Array();
        for (const fn of functions) {
            const available = availableSlots.get(table);
            const index = available?.length ? available.pop() : table.grow(1);
            if (!index) throw new Error('Invalid kernel slot');
            allocated.push(index);
            table.set(index, fn);
        }
        return Uint32Array.from(allocated);
    } catch {
        for (const index of allocated) waffleRemoveKernel(index, table);
        return new Uint32Array();
    }
}
export function waffleRemoveKernel(index, table) {
    table.set(index, null);
    if (!availableSlots.has(table)) availableSlots.set(table, []);
    availableSlots.get(table).push(index);
}
"#)]
    extern "C" {
        fn waffleInstallKernels(code: &[u8], memory: JsValue, table: JsValue, count: usize) -> Vec<u32>;
        fn waffleRemoveKernel(index: u32, table: JsValue);
    }

    pub struct Code(u32);
    type Run = unsafe extern "C" fn(*mut u64) -> i32;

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

    pub fn encode_module(kernels: &[&[Step]]) -> Vec<u8> {
        encode(kernels, true)
    }

    fn encode(kernels: &[&[Step]], simd: bool) -> Vec<u8> {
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

    impl Code {
        pub fn compile(steps: &[Step]) -> Option<Self> {
            Self::compile_batch(&[steps])?.pop()
        }

        pub fn compile_batch(kernels: &[&[Step]]) -> Option<Vec<Self>> {
            if kernels.is_empty() { return Some(Vec::new()); }
            let count = kernels.len();
            Self::install(&encode_module(kernels), count)
                .or_else(|| Self::install(&encode(kernels, false), count))
        }

        pub fn install(module: &[u8], count: usize) -> Option<Vec<Self>> {
            let indices = waffleInstallKernels(
                module,
                wasm_bindgen::memory(),
                wasm_bindgen::function_table(),
                count,
            );
            (indices.len() == count).then(|| indices.into_iter().map(Self).collect())
        }

        pub fn run(&self, registers: &mut Scratch) -> Exit {
            // The Wasm function pointer is the checked table index installed by compile.
            // Rust emits call_indirect for this call, with no JavaScript on dispatch.
            let run = unsafe { std::mem::transmute::<usize, Run>(self.0 as usize) };
            Exit::from_code(unsafe { run(registers.as_mut_ptr()) })
        }
    }

    impl Drop for Code {
        fn drop(&mut self) {
            waffleRemoveKernel(self.0, wasm_bindgen::function_table());
        }
    }
}

#[cfg(not(any(
    target_arch = "wasm32",
    all(
        any(target_arch = "x86_64", target_arch = "aarch64"),
        any(target_os = "linux", target_os = "macos", target_os = "windows")
    )
)))]
mod backend {
    use super::{Exit, Scratch, Step};

    pub struct Code;

    impl Code {
        pub fn compile(_: &[Step]) -> Option<Self> {
            None
        }

        pub fn compile_batch(_: &[&[Step]]) -> Option<Vec<Self>> {
            None
        }
        pub fn run(&self, _: &mut Scratch) -> Exit {
            Exit::Fallback
        }
    }
}

#[cfg(all(
    test,
    any(target_arch = "x86_64", target_arch = "aarch64"),
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
mod tests {
    use super::*;

    #[test]
    fn native_batch_vectorizes_independent_lanes_without_reordering_dependencies() {
        let math = |dst, lhs, rhs, op| Step::Math { dst, lhs, rhs, op };
        let independent = [math(4,0,2,Op::Add), math(5,1,3,Op::Add)];
        let dependent = [math(4,0,2,Op::Add), math(5,4,3,Op::Add)];
        assert!(math_pair(&independent).is_some());
        assert!(math_pair(&dependent).is_none());
        let mut batch = backend::Code::compile_batch(&[&independent, &dependent]).unwrap();
        let second = batch.pop().unwrap();
        let mut registers = [0; SCRATCH_SLOTS];
        registers[..4].copy_from_slice(&[1.0f64, 2., 3., 4.].map(f64::to_bits));
        assert_eq!(batch[0].run(&mut registers), Exit::Next);
        assert_eq!(registers[4..6], [4.0f64, 6.].map(f64::to_bits));
        drop(batch);
        assert_eq!(second.run(&mut registers), Exit::Next);
        assert_eq!(registers[4..6], [4.0f64, 8.].map(f64::to_bits));
    }

    #[test]
    fn native_integer_guards_preserve_exact_arithmetic() {
        let code = backend::Code::compile(&[
            Step::Integer { dst: 1, value: -2 },
            Step::IntMath { dst: 2, lhs: 0, rhs: 1, op: IntOp::Multiply },
            Step::IntMath { dst: 3, lhs: 2, rhs: 1, op: IntOp::Lt },
            Step::Guard { test: 3 },
        ]).unwrap();
        let mut registers = [0; SCRATCH_SLOTS];
        registers[0] = 3;
        assert_eq!(code.run(&mut registers), Exit::Next);
        assert_eq!(registers[2] as i64, -6);
        assert_eq!(registers[3], 1);
        registers[0] = 1;
        assert_eq!(code.run(&mut registers), Exit::Fallback, "branch leaves the trace");
        registers[0] = i64::MIN as u64;
        assert_eq!(code.run(&mut registers), Exit::Fallback, "signed multiply overflows");
    }

    #[test]
    fn native_integer_reporters_and_terminal_branch() {
        let code = backend::Code::compile(&[
            Step::Input { dst: 0, mask: 16, mode: InputMode::Pressed },
            Step::Input { dst: 1, mask: 16, mode: InputMode::Released },
            Step::Input { dst: 2, mask: 16, mode: InputMode::Held },
            Step::External { dst: 3, slot: ACTOR_SLOT },
            Step::IntMath { dst: 4, lhs: 0, rhs: 1, op: IntOp::Any },
            Step::Branch { test: 4 },
        ]).unwrap();
        let mut scratch = [0; SCRATCH_SLOTS];
        scratch[ACTOR_SLOT as usize] = 42;
        for (packed, values, exit) in [(16, [1, 0, 1, 42, 1], Exit::Next),
            (4096, [0, 1, 0, 42, 1], Exit::Next), (4112, [0, 0, 1, 42, 0], Exit::Jump)] {
            scratch[BUTTONS_SLOT as usize] = packed;
            assert_eq!(code.run(&mut scratch), exit);
            assert_eq!(scratch[..5], values);
        }
    }

    #[test]
    fn generated_native_code_calculates_reals_and_detects_nonfinite_intermediates() {
        let code = backend::Code::compile(&[
            Step::Real { dst: 1, value: 2.0 },
            Step::Math {
                dst: 2,
                lhs: 0,
                rhs: 1,
                op: Op::Multiply,
            },
            Step::Math {
                dst: 3,
                lhs: 1,
                rhs: 2,
                op: Op::Divide,
            },
        ])
        .expect("Cranelift kernel");
        let mut registers = [0; SCRATCH_SLOTS];
        registers[0] = 4.0f64.to_bits();
        assert_eq!(code.run(&mut registers), Exit::Next);
        assert_eq!(registers[2], 8.0f64.to_bits());
        assert_eq!(registers[3], 0.25f64.to_bits());
        for zero in [0.0, -0.0] {
            registers[0] = f64::to_bits(zero);
            assert_eq!(code.run(&mut registers), Exit::Next);
            assert_eq!(registers[3], 0.0f64.to_bits());
        }
        registers[0] = f64::MAX.to_bits();
        assert_eq!(code.run(&mut registers), Exit::Fallback);
    }
}

//! Bytecode emission for the native WaffleScript compiler.

use crate::{
    collections::{self, Aliases, Schema},
    expression::variable_name,
    initial::{Initial, Scope, extract},
    shader::Definitions,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet, HashMap},
    rc::Rc,
    sync::OnceLock,
};

mod validation;
pub use validation::References;

mod collection;
mod shaders;

type Result<T> = std::result::Result<T, String>;
type Object = Map<String, Value>;

const CONSTANT: u8 = 10;
const LOAD: u8 = 11;
const STORE: u8 = 12;
const CALCULATE: u8 = 13;
const BRANCH: u8 = 14;
const JUMP: u8 = 15;
const WAIT: u8 = 16;
const REAL: u8 = 17;
const STRING: u8 = 47;
const RESOURCE: u8 = 48;
const MESSAGE: u8 = 49;
const ENTITY_QUERY: u8 = 50;
const REPORTER: u8 = 143;
const REGISTERS: u8 = 64;
const MAX_CODE: usize = 60_000;

#[derive(Clone, Default, Serialize, Debug)]
pub struct Program {
    #[serde(rename = "b", with = "serde_bytes")]
    pub code: Vec<u8>,
    #[serde(rename = "n")]
    pub names: Vec<String>,
    #[serde(rename = "k")]
    pub integers: Vec<i64>,
    #[serde(rename = "f", skip_serializing_if = "Vec::is_empty")]
    pub reals: Vec<String>,
    #[serde(skip)]
    pub debug: Vec<DebugBlock>,
}

#[derive(Clone, Debug)]
pub struct DebugBlock {
    pub from: usize,
    pub to: usize,
    pub line: u64,
    pub file: String,
    pub op: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Type {
    Integer,
    Real,
    Boolean,
    String,
}

impl Type {
    fn name(self) -> &'static str {
        match self {
            Self::Integer => "integer",
            Self::Real => "real",
            Self::Boolean => "boolean",
            Self::String => "string",
        }
    }

    fn parse(name: &str) -> Result<Self> {
        match name {
            "integer" | "entity" => Ok(Self::Integer),
            "real" => Ok(Self::Real),
            "boolean" => Ok(Self::Boolean),
            "string" => Ok(Self::String),
            _ => Err(format!("Unknown type {name}")),
        }
    }

    fn numeric(self) -> bool {
        matches!(self, Self::Integer | Self::Real)
    }

    fn default_value(self) -> Value {
        match self {
            Self::Integer => 0.into(),
            Self::Real => json!({"real": 0}),
            Self::Boolean => false.into(),
            Self::String => "".into(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Instructions {
    blocks: HashMap<String, Command>,
    actor_readings: Vec<(String, String)>,
    entity_queries: Vec<Signature>,
    reporters: Vec<Signature>,
    buttons: Vec<String>,
    message_inputs: HashMap<String, String>,
    operations: Vec<String>,
}

type Signature = (String, String, Vec<Value>);

#[derive(Deserialize)]
struct Command {
    opcode: Option<u8>,
    fields: Vec<Field>,
}

#[derive(Deserialize)]
pub(crate) struct Field {
    pub(crate) name: String,
    kind: Value,
    pub(crate) fallback: Value,
    pub(crate) optional: bool,
}

fn instructions() -> &'static Instructions {
    static INSTRUCTIONS: OnceLock<Instructions> = OnceLock::new();
    INSTRUCTIONS.get_or_init(|| {
        serde_json::from_str(include_str!("instructions.json")).expect("valid VM metadata")
    })
}

pub(crate) fn command_fields(name: &str) -> Option<&'static [Field]> {
    instructions()
        .blocks
        .get(name)
        .map(|command| command.fields.as_slice())
}

fn scopes(name: &str) -> Result<(u8, Type, &'static str)> {
    match name {
        "local" => Ok((0, Type::Integer, "")),
        "global" | "static" => Ok((1, Type::Integer, "")),
        "flag" => Ok((2, Type::Boolean, "")),
        "local_real" => Ok((9, Type::Real, "real.")),
        "global_real" | "static_real" => Ok((10, Type::Real, "real.")),
        "local_bool" => Ok((11, Type::Boolean, "bool.")),
        "global_bool" | "static_bool" => Ok((12, Type::Boolean, "bool.")),
        "local_string" => Ok((13, Type::String, "text.")),
        "global_string" | "static_string" => Ok((14, Type::String, "text.")),
        _ => Err(format!("Unknown variable scope: {name}")),
    }
}

#[derive(Default)]
struct Flow {
    returns: Vec<usize>,
    loops: Vec<Loop>,
}

#[derive(Default)]
struct Loop {
    breaks: Vec<usize>,
    continues: Vec<usize>,
}

#[derive(Clone, Copy)]
enum Binding {
    Scalar(Type, u8),
    Enum { member_type: usize, register: u8 },
}

struct Member<'a> {
    name: &'a str,
    key: &'a str,
    tag: i64,
    flags: bool,
    identity: usize,
    width: u8,
    fields: &'a [Value],
}

#[derive(Clone, Default)]
pub struct Usage {
    pub dependencies: BTreeSet<String>,
    pub hud_sprites: BTreeSet<String>,
    pub background_sprites: BTreeSet<String>,
    pub background_images: BTreeSet<String>,
    pub fonts: BTreeSet<String>,
    pub text_color: bool,
    pub type_text: bool,
    pub math_sign: bool,
    pub command_abi: u32,
    pub shader_presets: BTreeSet<String>,
    pub shader_assets: BTreeSet<String>,
    pub assigns_player: bool,
    pub script_jump: bool,
    pub script_gravity: bool,
    pub script_border: bool,
    pub tile_sensing: bool,
}

impl Usage {
    fn extend(&mut self, other: Self) {
        self.dependencies.extend(other.dependencies);
        self.hud_sprites.extend(other.hud_sprites);
        self.background_sprites.extend(other.background_sprites);
        self.background_images.extend(other.background_images);
        self.fonts.extend(other.fonts);
        self.text_color |= other.text_color;
        self.type_text |= other.type_text;
        self.math_sign |= other.math_sign;
        self.command_abi = self.command_abi.max(other.command_abi);
        self.shader_presets.extend(other.shader_presets);
        self.shader_assets.extend(other.shader_assets);
        self.assigns_player |= other.assigns_player;
        self.script_jump |= other.script_jump;
        self.script_gravity |= other.script_gravity;
        self.script_border |= other.script_border;
        self.tile_sensing |= other.tile_sensing;
    }

    fn command(&mut self, op: &str, row: &Value) {
        self.type_text |= op == "type_text";
        let supplied = |key: &str| {
            text(row, key)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        };
        let (target, name) = match op {
            "spawn" => (
                &mut self.dependencies,
                Some(supplied("sprite").unwrap_or_else(|| "drone".into())),
            ),
            "fire_projectile" => (
                &mut self.dependencies,
                Some(supplied("projectile").unwrap_or_else(|| "spark".into())),
            ),
            "draw_hud_sprite" => (&mut self.hud_sprites, supplied("sprite")),
            "draw_background_sprite" => (&mut self.background_sprites, supplied("sprite")),
            "set_room_background_image" => (&mut self.background_images, supplied("image")),
            "draw_text" | "type_text" | "set_hud_font" => (&mut self.fonts, supplied("font")),
            "set_room_shader" => (&mut self.shader_presets, supplied("shader")),
            "reset_room_shader" => (&mut self.shader_presets, Some("none".into())),
            "set_room_wind" => (&mut self.shader_presets, Some("wind".into())),
            _ => {
                self.assigns_player |= op == "assign_entity_player";
                self.text_color |= op == "set_text_color";
                self.script_jump |= matches!(op, "jump" | "jump_force");
                self.script_gravity |= op == "apply_gravity";
                self.script_border |= matches!(op, "set_room_border" | "set_room_exit");
                if op == "save_game" {
                    self.command_abi = self.command_abi.max(45);
                }
                if op == "set_room_exit" {
                    self.command_abi = self.command_abi.max(if exit_mode(row) { 44 } else { 43 });
                }
                return;
            }
        };
        if let Some(name) = name {
            target.insert(name);
        }
    }
}

fn exit_mode(row: &Value) -> bool {
    !row["seamless"].is_null() && row["seamless"].as_bool() != Some(true)
}

struct Emitter<'a> {
    program: Program,
    usage: Usage,
    unit: &'a Value,
    modules: &'a Object,
    static_owner: &'a str,
    parameters: HashMap<String, Rc<Argument<'a>>>,
    active: Vec<usize>,
    stack: u8,
    nodes: usize,
    bindings: HashMap<String, Binding>,
    contact: Option<u8>,
    each: Option<u8>,
    pixel_units: bool,
    schema: &'a Schema,
    aliases: &'a Aliases,
    global_constants: &'a Object,
    shaders: Option<&'a Definitions>,
    unavailable_shaders: Option<&'a BTreeMap<String, String>>,
    scope: Option<Scope>,
    references: Option<&'a References>,
}

#[derive(Clone)]
struct Environment<'a> {
    unit: &'a Value,
    parameters: HashMap<String, Rc<Argument<'a>>>,
    bindings: HashMap<String, Binding>,
    active: Vec<usize>,
    contact: Option<u8>,
    each: Option<u8>,
}

struct Argument<'a> {
    value: Value,
    expected: Type,
    used: Cell<bool>,
    caller: Rc<Environment<'a>>,
}

/// Compile parsed event bodies with the native emitter. Project-level linking and
/// engine registry validation are supplied by the higher-level compiler.
pub fn compile_events(script: &Value, pixel_units: bool) -> Result<MapPrograms> {
    compile_linked_events(script, &Map::new(), pixel_units)
}

pub fn compile_linked_events(
    script: &Value,
    modules: &Object,
    pixel_units: bool,
) -> Result<MapPrograms> {
    Ok(compile_with_scope(script, modules, pixel_units, None)?.events)
}

#[derive(Clone)]
pub struct CompiledScript {
    pub events: MapPrograms,
    pub initial: Initial,
    pub usage: Usage,
}

pub fn compile_with_scope(
    script: &Value,
    modules: &Object,
    pixel_units: bool,
    scope: Option<Scope>,
) -> Result<CompiledScript> {
    let empty = Map::new();
    let schema = Schema::validate(&script["collections"])?;
    let aliases = collections::aliases(
        script["declarations"]["globals"]
            .as_object()
            .unwrap_or(&empty),
        script["declarations"]["flags"]
            .as_object()
            .unwrap_or(&empty),
        &empty,
    );
    compile_for_project(
        script,
        modules,
        ScriptRegistry {
            pixel_units,
            scope,
            static_owner: "script",
            schema: &schema,
            aliases: &aliases,
            global_constants: &empty,
            shaders: None,
            unavailable_shaders: None,
            references: None,
        },
    )
}

#[derive(Clone, Copy)]
pub struct ScriptRegistry<'a> {
    pub pixel_units: bool,
    pub scope: Option<Scope>,
    pub static_owner: &'a str,
    pub schema: &'a Schema,
    pub aliases: &'a Aliases,
    pub global_constants: &'a Object,
    pub shaders: Option<&'a Definitions>,
    pub unavailable_shaders: Option<&'a BTreeMap<String, String>>,
    pub references: Option<&'a References>,
}

pub fn compile_for_project(
    script: &Value,
    modules: &Object,
    registry: ScriptRegistry<'_>,
) -> Result<CompiledScript> {
    validation::definition(script, modules, registry)?;
    let ScriptRegistry {
        pixel_units,
        scope,
        static_owner,
        schema,
        aliases,
        global_constants,
        shaders,
        unavailable_shaders,
        references,
    } = registry;
    let mut programs = MapPrograms::new();
    let empty = Map::new();
    let (events, initial) = extract(script["events"].as_object().unwrap_or(&empty), scope)?;
    let mut total_nodes = 0;
    let mut usage = Usage::default();
    let emitter = |nodes| Emitter {
        program: Program::default(),
        usage: Usage::default(),
        unit: script,
        modules,
        static_owner,
        parameters: HashMap::new(),
        active: Vec::new(),
        stack: 0,
        nodes,
        bindings: HashMap::new(),
        contact: None,
        each: None,
        pixel_units,
        schema,
        aliases,
        global_constants,
        shaders,
        unavailable_shaders,
        scope,
        references,
    };
    for (event, body) in events.iter() {
        validation::event(event, registry)?;
        let mut compiler = emitter(total_nodes);
        let mut flow = Flow::default();
        compiler.sequence(body, 0, &mut flow)?;
        compiler.patch_all(&flow.returns, compiler.pc())?;
        total_nodes = compiler.nodes;
        usage.extend(compiler.usage);
        if !compiler.program.code.is_empty() {
            programs.insert(event.clone(), compiler.program);
        }
    }
    if let Some(routines) = script["routines"].as_object() {
        for (name, routine) in routines {
            let args = validation::routine(name, routine)?;
            let mut compiler = emitter(0);
            let function = !routine["body"].is_array();
            compiler
                .invoke(name, &args, function, 0, |compiler, routine| {
                    if function {
                        compiler.expression(&routine["result"], 0, 1)?;
                    } else {
                        let mut flow = Flow::default();
                        compiler.sequence(&routine["body"], 1, &mut flow)?;
                        compiler.patch_all(&flow.returns, compiler.pc())?;
                    }
                    Ok(())
                })
                .map_err(|error| format!("Routine {name:?}: {error}"))?;
        }
    }
    Ok(CompiledScript {
        events: programs,
        initial,
        usage,
    })
}

pub type MapPrograms = std::collections::BTreeMap<String, Program>;

impl<'a> Emitter<'a> {
    fn environment(&self) -> Environment<'a> {
        Environment {
            unit: self.unit,
            parameters: self.parameters.clone(),
            bindings: self.bindings.clone(),
            active: self.active.clone(),
            contact: self.contact,
            each: self.each,
        }
    }

    fn restore(&mut self, environment: Environment<'a>) {
        self.unit = environment.unit;
        self.parameters = environment.parameters;
        self.bindings = environment.bindings;
        self.active = environment.active;
        self.contact = environment.contact;
        self.each = environment.each;
    }

    fn imported(&self, name: &str) -> bool {
        self.unit["imports"]
            .as_array()
            .is_some_and(|imports| imports.iter().any(|value| value == name))
    }

    fn argument(
        &mut self,
        name: &str,
        argument: &Argument<'a>,
        target: u8,
        depth: u8,
    ) -> Result<Type> {
        let current = self.environment();
        self.restore((*argument.caller).clone());
        let result = self
            .expression(&argument.value, target, depth + 1)
            .and_then(|actual| {
                self.coerce(
                    actual,
                    argument.expected,
                    &format!("Parameter {name}"),
                    target,
                )?;
                Ok(argument.expected)
            });
        self.restore(current);
        result
    }

    fn invoke<T>(
        &mut self,
        name: &str,
        args: &[Value],
        function: bool,
        depth: u8,
        compile: impl FnOnce(&mut Self, &'a Value) -> Result<T>,
    ) -> Result<T> {
        let current = self.environment();
        let owner;
        let key;
        if let Some((namespace, routine)) = name.split_once('.') {
            if routine.contains('.') || !self.imported(namespace) {
                return Err(format!("Import the module before calling {name}"));
            }
            owner = self
                .modules
                .get(namespace)
                .ok_or_else(|| format!("Unknown module {namespace}"))?;
            key = routine;
        } else {
            owner = self.unit;
            key = name;
        }
        let routine = owner["routines"]
            .get(key)
            .filter(|routine| function != routine["body"].is_array())
            .ok_or_else(|| {
                format!(
                    "Unknown {} {name}",
                    if function { "function" } else { "procedure" }
                )
            })?;
        let identity = std::ptr::from_ref(routine).addr();
        if self.active.contains(&identity) {
            return Err(format!("Recursive call to {name}"));
        }
        let params = routine["params"]
            .as_array()
            .ok_or("Give each parameter a name and an optional type")?;
        if args.len() != params.len() {
            return Err(format!("{name} takes {} arguments", params.len()));
        }
        let caller = Rc::new(current.clone());
        let mut bindings = HashMap::new();
        for (index, (parameter, value)) in params.iter().zip(args).enumerate() {
            let parameter = parameter.as_str().ok_or("Give each parameter a name")?;
            let expected = Type::parse(
                routine["paramTypes"]
                    .get(index)
                    .and_then(Value::as_str)
                    .unwrap_or("integer"),
            )?;
            bindings.insert(
                parameter.to_owned(),
                Rc::new(Argument {
                    value: value.clone(),
                    expected,
                    used: Cell::new(false),
                    caller: Rc::clone(&caller),
                }),
            );
        }
        self.unit = owner;
        self.parameters = bindings.clone();
        self.bindings.clear();
        self.contact = None;
        self.each = None;
        self.active.push(identity);
        let result = compile(self, routine);
        self.restore(current);
        let result = result?;
        for parameter in params {
            let parameter = parameter.as_str().expect("checked parameter name");
            let binding = &bindings[parameter];
            if !binding.used.get() {
                let output = std::mem::take(&mut self.program);
                let usage = std::mem::take(&mut self.usage);
                let checked = self.argument(parameter, binding, 0, depth);
                self.program = output;
                self.usage = usage;
                checked?;
            }
        }
        Ok(result)
    }

    fn pc(&self) -> usize {
        self.program.code.len()
    }

    fn enter(&mut self, depth: u8) -> Result<()> {
        self.nodes += 1;
        if self.nodes > 2048 || depth > 32 || self.pc() > MAX_CODE {
            return Err("Script is too large or too deeply nested".into());
        }
        Ok(())
    }

    fn bytes(&mut self, bytes: &[u8]) {
        self.program.code.extend_from_slice(bytes);
    }

    fn word(&mut self, word: u16) {
        self.bytes(&word.to_le_bytes());
    }

    fn named(&mut self, name: &str) -> u16 {
        pool(&mut self.program.names, name.to_owned())
    }

    fn integer(&mut self, register: u8, value: i64) {
        let index = pool(&mut self.program.integers, value);
        self.bytes(&[CONSTANT, register]);
        self.word(index);
    }

    fn real(&mut self, register: u8, value: f64) {
        let index = pool(
            &mut self.program.reals,
            if value == 0.0 {
                "0".into()
            } else {
                value.to_string()
            },
        );
        self.bytes(&[REAL, register]);
        self.word(index);
    }

    fn load(&mut self, register: u8, scope: u8, index: u16) {
        self.bytes(&[LOAD, register, scope]);
        self.word(index);
    }

    fn calc(&mut self, result: u8, op: &str, lhs: u8, rhs: u8) {
        let code = index(&instructions().operations, op).expect("known VM operation");
        self.bytes(&[CALCULATE, result, code as u8, lhs, rhs]);
    }

    fn promote(&mut self, register: u8) {
        self.calc(register, "to_real", register, register);
    }

    fn coerce(&mut self, actual: Type, expected: Type, label: &str, register: u8) -> Result<()> {
        match (actual, expected) {
            (actual, expected) if actual == expected => Ok(()),
            (Type::Integer, Type::Real) => {
                self.promote(register);
                Ok(())
            }
            (actual, Type::Boolean) if actual.numeric() => {
                let zero = register + 1;
                self.register(zero)?;
                if actual == Type::Integer {
                    self.integer(zero, 0);
                } else {
                    self.real(zero, 0.0);
                }
                self.calc(register, "not_equal", register, zero);
                Ok(())
            }
            (_, expected) => {
                let article = if expected == Type::Integer { "an" } else { "a" };
                let hint = if expected == Type::Integer && actual == Type::Real {
                    ". Use an explicit conversion such as math.to_integer."
                } else {
                    ""
                };
                Err(format!(
                    "{label} requires {article} {} value{hint}",
                    expected.name()
                ))
            }
        }
    }

    fn register(&self, register: u8) -> Result<()> {
        if register >= REGISTERS - self.stack {
            Err("Expression needs too many registers".into())
        } else {
            Ok(())
        }
    }

    fn reserve(&mut self, width: u8) -> Result<u8> {
        if self.stack + width > 62 {
            return Err("Too many stack locals or nested loops".into());
        }
        self.stack += width;
        Ok(REGISTERS - self.stack)
    }

    fn branch(&mut self, register: u8) -> usize {
        self.bytes(&[BRANCH, register, 0, 0]);
        self.pc() - 2
    }

    fn jump(&mut self) -> usize {
        self.bytes(&[JUMP, 0, 0]);
        self.pc() - 2
    }

    fn patch(&mut self, offset: usize, target: usize) -> Result<()> {
        let target = u16::try_from(target).map_err(|_| "Script bytecode exceeds 64 KiB")?;
        self.program.code[offset..offset + 2].copy_from_slice(&target.to_le_bytes());
        Ok(())
    }

    fn patch_all(&mut self, offsets: &[usize], target: usize) -> Result<()> {
        for offset in offsets {
            self.patch(*offset, target)?;
        }
        Ok(())
    }

    fn expression(&mut self, value: &Value, target: u8, depth: u8) -> Result<Type> {
        self.enter(depth)?;
        self.register(target)?;
        if let Some(text) = value.as_str() {
            if text.len() > 4096 {
                return Err("Use up to 4096 bytes per string".into());
            }
            let name = self.named(text);
            self.bytes(&[STRING, target]);
            self.word(name);
            return Ok(Type::String);
        }
        if let Some(number) = value
            .get("real")
            .and_then(Value::as_f64)
            .or_else(|| value.as_f64().filter(|number| number.fract() != 0.0))
        {
            self.real(target, number);
            return Ok(Type::Real);
        }
        if let Some(number) = value.as_i64() {
            if number.unsigned_abs() > 9_007_199_254_740_991 {
                return Err("Use an exact integer in expressions".into());
            }
            self.integer(target, number);
            return Ok(Type::Integer);
        }
        if let Some(boolean) = value.as_bool() {
            self.integer(target, i64::from(boolean));
            return Ok(Type::Boolean);
        }
        if let Some(text) = text(value, "text") {
            if self
                .references
                .is_some_and(|catalog| !catalog.resources.contains(text))
            {
                return Err(format!("Add text key in Resources: {text}"));
            }
            let name = self.identifier(text)?;
            self.bytes(&[RESOURCE, target]);
            self.word(name);
            return Ok(Type::String);
        }
        if let Some(name) = text(value, "constant") {
            let literal = self.unit["constants"]
                .get(name)
                .or_else(|| self.global_constants.get(name))
                .ok_or_else(|| format!("Unknown constant {name}"))?;
            if collections::literal_type(literal).is_none() {
                return Err(format!("Invalid constant {name}"));
            }
            return self.expression(literal, target, depth + 1);
        }
        if value.get("variant").is_some() {
            let member = find_member(self.unit, value)?;
            let args = variant_args(value)?;
            if !member.flags || !args.is_empty() {
                return Err("Construct an enum with let or match".into());
            }
            return self.expression(&Value::from(1i64 << member.tag), target, depth + 1);
        }
        if let Some(name) = text(value, "param") {
            if let Some(binding) = self.bindings.get(name).copied() {
                let Binding::Scalar(ty, source) = binding else {
                    return Err("Use an enum local as a match subject".into());
                };
                self.calc(target, "copy", source, source);
                return Ok(ty);
            }
            let argument = self
                .parameters
                .get(name)
                .cloned()
                .ok_or_else(|| format!("Unknown parameter {name}"))?;
            argument.used.set(true);
            return self.argument(name, &argument, target, depth);
        }
        if let Some(name) = text(value, "get") {
            let (scope, ty, name) = self.variable(text(value, "scope").unwrap_or_default(), name)?;
            let name = self.named(&name);
            self.load(target, scope, name);
            return Ok(ty);
        }
        for (field, scope, ty) in [
            ("item", 4, Type::Integer),
            ("action", 6, Type::Boolean),
            ("pressed", 7, Type::Boolean),
            ("released", 8, Type::Boolean),
        ] {
            if let Some(id) = text(value, field) {
                if let Some(catalog) = self.references {
                    if field == "item" && !catalog.items.contains(id) {
                        return Err(format!("Register the item: {id}"));
                    }
                    if field != "item" && !catalog.controls.contains(id) {
                        return Err(format!("Map action in the Game script: {id}"));
                    }
                }
                let name = self.identifier(id)?;
                self.load(target, scope, name);
                return Ok(ty);
            }
        }
        if let Some(actor) = text(value, "actor") {
            let (code, (_, ty)) = instructions()
                .actor_readings
                .iter()
                .enumerate()
                .find(|(_, (name, _))| name == actor)
                .ok_or_else(|| format!("Unknown actor property {actor}"))?;
            self.load(target, 5, code as u16);
            return Type::parse(ty);
        }
        if let Some(button) = text(value, "button") {
            let code = index(&instructions().buttons, button)
                .ok_or_else(|| format!("Unknown button: {button}"))?;
            self.load(target, 3, code as u16);
            return Ok(Type::Boolean);
        }
        if value["contact"] == true {
            let cursor = self.contact.ok_or("Use contact.entity inside for each contact, or pass it to a routine as an argument")?;
            self.integer(target, 0);
            self.calc(target, "add", cursor, target);
            return Ok(Type::Integer);
        }
        if value["selectedEntity"] == true {
            let cursor = self.each.ok_or("Use each.entity inside for each entity or for each player, or pass it to a routine as an argument")?;
            self.bytes(&[157, 8, cursor, 0, 0, cursor - 3, target]);
            return Ok(Type::Integer);
        }
        if let Some(operation) = text(value, "calc") {
            let zero = Value::from(0);
            let left = value.get("left").unwrap_or(&zero);
            let right = value.get("right").unwrap_or(&zero);
            return self.calculate(operation, left, right, target, depth);
        }
        if let Some(name) = text(value, "call") {
            return self.call_expression(name, &value["args"], target, depth);
        }
        Err("Invalid expression".into())
    }

    fn identifier(&mut self, name: &str) -> Result<u16> {
        if !variable_name(name) {
            return Err(format!(
                "Name {name:?}: Use letters, digits, or underscores, starting with a letter or underscore"
            ));
        }
        Ok(self.named(name))
    }

    fn call_expression(&mut self, name: &str, args: &Value, target: u8, depth: u8) -> Result<Type> {
        let args = args.as_array().ok_or("Expected an argument list")?;
        let namespace = name.split('.').next().unwrap_or("");
        let imported = self.imported(namespace);
        if !imported
            && let Some((code, (_, result, params))) = signature(&instructions().reporters, name)
        {
            let inferred = self.typed_arguments(name, args, params, target, depth, usize::MAX)?;
            self.usage.tile_sensing |= namespace == "tile";
            self.usage.math_sign |= name == "math.sign";
            if name == "physics.edge_ahead" {
                self.usage.command_abi = self.usage.command_abi.max(48);
            }
            self.bytes(&[REPORTER, target, code]);
            for offset in 0..3 {
                self.word(u16::from(if offset < params.len() {
                    target + offset as u8
                } else {
                    target
                }));
            }
            return if result == "numeric" {
                inferred.ok_or("Expected a numeric argument".into())
            } else {
                Type::parse(result)
            };
        }
        if let Some(code) = collection::QUERIES.iter().position(|query| name == *query) {
            return self.collection_query(name, code, args, target, depth);
        }
        if !imported && let Some(query) = name.strip_prefix("entity.") {
            if query == "on_tile_top" && self.scope.is_some_and(|scope| scope != Scope::Tile) {
                return Err("Use the tile top query in a tile script".into());
            }
            let (code, (_, result, params)) = signature(&instructions().entity_queries, query)
                .ok_or_else(|| format!("Unknown entity query {query}"))?;
            self.typed_arguments(
                name,
                args,
                params,
                target,
                depth,
                if query == "nearest_tagged" {
                    2
                } else {
                    usize::MAX
                },
            )?;
            let code = if query == "nearest_tagged" {
                match args.get(2).and_then(Value::as_str) {
                    Some("non_clones") => 25,
                    Some("clones") => 26,
                    _ => code,
                }
            } else {
                code
            };
            self.bytes(&[
                ENTITY_QUERY,
                target,
                code,
                target,
                if params.len() > 1 { target + 1 } else { target },
            ]);
            return Type::parse(result);
        }
        if !imported && let Some(operation) = name.strip_prefix("math.") {
            let unary = unary_math(operation);
            if !unary && !matches!(operation, "min" | "max" | "atan2" | "pow") {
                return Err(format!("Unknown math function {operation}"));
            }
            let count = if unary { 1 } else { 2 };
            if args.len() != count {
                let plural = if unary { "" } else { "s" };
                return Err(format!("{name} takes {count} argument{plural}"));
            }
            return self.calculate(
                operation,
                &args[0],
                args.get(1).unwrap_or(&Value::Null),
                target,
                depth,
            );
        }
        if name == "item_key" {
            if args.len() != 1
                || !args[0].as_str().is_some_and(|id| {
                    variable_name(id)
                        && self
                            .references
                            .is_none_or(|catalog| catalog.items.contains(id))
                })
            {
                return Err("Choose a registered item for item_key".into());
            }
            return self.expression(&args[0], target, depth + 1);
        }
        self.invoke(name, args, true, depth, |emitter, routine| {
            emitter.expression(&routine["result"], target, depth + 1)
        })
    }

    fn typed_arguments(
        &mut self,
        name: &str,
        args: &[Value],
        params: &[Value],
        target: u8,
        depth: u8,
        skip: usize,
    ) -> Result<Option<Type>> {
        if args.len() != params.len() {
            return Err(format!("{name} takes {} arguments", params.len()));
        }
        let mut inferred = None;
        let mut integers = Vec::new();
        for (index, (value, expected)) in args.iter().zip(params).enumerate() {
            let register = target + index as u8;
            if let Some(choices) = expected.as_array()
                && !choices.contains(value)
            {
                return Err(format!(
                    "Choose {} for {name}",
                    choices
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            if index == skip {
                continue;
            }
            let actual = self.expression(value, register, depth + 1)?;
            match expected.as_str() {
                Some("numeric" | "number") => {
                    if !actual.numeric() {
                        return Err(format!("{name} requires numeric values"));
                    }
                    if expected == "numeric" {
                        if actual == Type::Integer {
                            integers.push(register);
                        }
                        if actual == Type::Real || inferred.is_none() {
                            inferred = Some(actual);
                        }
                    }
                }
                Some("tile") => {
                    if !value.as_str().is_some_and(|tile| {
                        !tile.is_empty()
                            && self
                                .references
                                .is_none_or(|catalog| catalog.tiles.contains(tile))
                    }) {
                        return Err(format!("Choose a project tile for {name}"));
                    }
                    self.coerce(actual, Type::String, name, register)?;
                }
                Some(kind) => self.coerce(actual, Type::parse(kind)?, name, register)?,
                None => self.coerce(actual, Type::String, name, register)?,
            }
        }
        if inferred == Some(Type::Real) {
            for register in integers {
                self.promote(register);
            }
        }
        Ok(inferred)
    }

    fn calculate(
        &mut self,
        operation: &str,
        lhs: &Value,
        rhs: &Value,
        target: u8,
        depth: u8,
    ) -> Result<Type> {
        if operation == "negate" {
            return self.calculate("multiply", lhs, &Value::from(-1), target, depth);
        }
        if index(&instructions().operations, operation).is_none() {
            return Err(format!("Unknown operation: {operation}"));
        }
        let mut ty = self.expression(lhs, target, depth + 1)?;
        let unary = operation == "not" || unary_math(operation);
        let next = target + 1;
        if matches!(
            operation,
            "bit_and"
                | "bit_or"
                | "bit_xor"
                | "bit_not"
                | "shift_left"
                | "shift_right"
                | "integer_divide"
        ) {
            let binary = operation != "bit_not";
            if ty != Type::Integer
                || (binary && self.expression(rhs, next, depth + 1)? != Type::Integer)
            {
                return Err(format!("{operation} requires integer operands"));
            }
            self.calc(
                target,
                operation,
                target,
                if binary { next } else { target },
            );
            return Ok(Type::Integer);
        }
        if operation == "to_integer" {
            if ty == Type::Real {
                self.calc(target, "trunc", target, target);
            } else if !matches!(ty, Type::Integer | Type::Boolean) {
                return Err(format!("{operation} requires a number or boolean"));
            }
            return Ok(Type::Integer);
        }
        if operation == "to_real" {
            if !ty.numeric() {
                return Err(format!("{operation} requires a number"));
            }
            if ty == Type::Integer {
                self.promote(target);
            }
            return Ok(Type::Real);
        }
        let boolean = matches!(operation, "and" | "or" | "not");
        let compares = matches!(
            operation,
            "equal" | "not_equal" | "greater" | "greater_equal" | "less" | "less_equal"
        );
        let equality = matches!(operation, "equal" | "not_equal");
        let rounds = matches!(operation, "floor" | "ceil" | "round" | "trunc");
        if rounds && ty == Type::Integer {
            return Ok(Type::Integer);
        }
        if boolean {
            self.coerce(ty, Type::Boolean, operation, target)?;
        } else if rounds
            || matches!(
                operation,
                "sqrt"
                    | "sin"
                    | "cos"
                    | "tan"
                    | "asin"
                    | "acos"
                    | "atan"
                    | "atan2"
                    | "pow"
                    | "log"
                    | "exp"
            )
        {
            self.coerce(ty, Type::Real, operation, target)?;
            ty = Type::Real;
        } else if !(equality || ty.numeric() || (ty == Type::String && operation == "add")) {
            let hint = if operation == "add" {
                " or two strings"
            } else {
                ""
            };
            return Err(format!("{operation} requires numeric operands{hint}"));
        }
        if !unary {
            let other = self.expression(rhs, next, depth + 1)?;
            if !boolean && ty.numeric() && other.numeric() && ty != other {
                self.promote(if ty == Type::Integer { target } else { next });
                ty = Type::Real;
            } else {
                self.coerce(
                    other,
                    if boolean { Type::Boolean } else { ty },
                    operation,
                    next,
                )?;
            }
        }
        self.calc(target, operation, target, if unary { target } else { next });
        Ok(if compares || boolean {
            Type::Boolean
        } else if rounds {
            Type::Integer
        } else {
            ty
        })
    }

    fn sequence(&mut self, rows: &Value, depth: u8, flow: &mut Flow) -> Result<()> {
        self.enter(depth)?;
        let rows = rows.as_array().ok_or("Expected a list of blocks")?;
        let parent = self.bindings.clone();
        let stack = self.stack;
        let mut locals = std::collections::HashSet::new();
        for row in rows {
            self.enter(depth)?;
            let from = self.pc();
            let file = self.unit["_debug_file"].as_str();
            let op = text(row, "op").unwrap_or_default();
            match op {
                "set" | "change" => self.assignment(row, op, depth)?,
                "let" => {
                    let name = text(row, "name")
                        .filter(|name| variable_name(name) && *name != "_" && locals.insert(*name))
                        .ok_or("Choose a unique stack local name")?;
                    let binding = self.stack_value(&row["value"], depth)?;
                    self.bindings.insert(name.into(), binding);
                }
                "if" => self.conditions(row, depth, flow)?,
                "match" => self.match_value(row, depth, flow)?,
                "while" | "repeat" | "for_range" | "for_contact" | "for_entity" => {
                    self.loop_block(row, op, depth, flow)?
                }
                "return" => flow.returns.push(self.jump()),
                "break" | "continue" => {
                    let active = flow
                        .loops
                        .last_mut()
                        .ok_or_else(|| format!("Use {op} inside a loop"))?;
                    if op == "break" {
                        active.breaks.push(self.jump());
                    } else {
                        active.continues.push(self.jump());
                    }
                }
                "wait" | "wait_seconds" => {
                    let fallback = Value::from(1);
                    let duration = if op == "wait" {
                        row.get("ticks").unwrap_or(&fallback).clone()
                    } else {
                        json!({"calc":"ceil","left":{"calc":"multiply","left":row.get("seconds").unwrap_or(&fallback),"right":60}})
                    };
                    let ty = self.expression(&duration, 0, depth + 1)?;
                    self.coerce(ty, Type::Integer, op, 0)?;
                    self.bytes(&[WAIT, 0]);
                }
                "call" => {
                    let name = text(row, "name").ok_or("Expected a procedure name")?;
                    let args = row["args"].as_array().ok_or("Expected an argument list")?;
                    self.invoke(name, args, false, depth, |emitter, routine| {
                        let mut routine_flow = Flow::default();
                        emitter.sequence(&routine["body"], depth + 1, &mut routine_flow)?;
                        emitter.patch_all(&routine_flow.returns, emitter.pc())
                    })?;
                }
                "inventory_set"
                    if row["inventory"] == "game"
                        && text(row, "property").is_some_and(|path| {
                            self.aliases
                                .get("game")
                                .is_some_and(|fields| fields.contains_key(path))
                        }) =>
                {
                    self.store_game_property(row, depth)?
                }
                "apply_shaders" | "apply_background_shaders" => {
                    self.shader_pipeline(row, op == "apply_background_shaders", depth)?
                }
                "init_properties" => {
                    return Err("Connect one Init properties block directly below On init or On game startup".into());
                }
                _ => self.command(row, op, depth)?,
            }
            if let (Some(file), Some(line)) = (file, row["_debug_line"].as_u64())
                && from < self.pc()
            {
                self.program.debug.push(DebugBlock {
                    from,
                    to: self.pc(),
                    line,
                    file: file.into(),
                    op: op.into(),
                });
            }
        }
        self.bindings = parent;
        self.stack = stack;
        Ok(())
    }

    fn variable(&self, scope: &str, name: &str) -> Result<(u8, Type, String)> {
        let (code, ty, prefix) = scopes(scope)?;
        let name = if scope == "static" || scope.starts_with("static_") {
            let owner = self.modules.iter().find(|(_, unit)| std::ptr::eq(*unit, self.unit))
                .map_or_else(|| std::borrow::Cow::Borrowed(self.static_owner),
                    |(id, _)| std::borrow::Cow::Owned(format!("module:{id}")));
            format!("{prefix}@static.{}:{owner}:{name}", owner.len())
        } else { format!("{prefix}{name}") };
        Ok((code, ty, name))
    }

    fn assignment(&mut self, row: &Value, op: &str, depth: u8) -> Result<()> {
        let name = text(row, "name").ok_or("Expected a variable name")?;
        let scope = text(row, "scope").unwrap_or_default();
        let (code, ty, storage) = self.variable(scope, name)?;
        let default = ty.default_value();
        let mut value = row.get("value").unwrap_or(&default);
        let changed;
        if op == "change" {
            if !ty.numeric() {
                return Err("Change by requires a numeric variable".into());
            }
            changed = json!({"calc":"add","left":{"scope":scope,"get":name},"right":value});
            value = &changed;
        }
        let actual = self.expression(value, 0, depth + 1)?;
        if ty == Type::Integer && actual == Type::Real {
            return Err(format!(
                "Variable {name} requires an integer value. Use {scope}_real.{name} to keep decimals, or convert the value with math.to_integer."
            ));
        }
        self.coerce(actual, ty, &format!("Variable {name}"), 0)?;
        let id = self.named(&storage);
        self.bytes(&[STORE, code]);
        self.word(id);
        self.bytes(&[0]);
        Ok(())
    }

    fn conditions(&mut self, mut row: &Value, depth: u8, flow: &mut Flow) -> Result<()> {
        let empty = json!([]);
        let mut end = Vec::new();
        loop {
            let ty = self.expression(
                row.get("condition").unwrap_or(&Value::Bool(false)),
                0,
                depth + 1,
            )?;
            self.coerce(ty, Type::Boolean, "if", 0)?;
            let no = self.branch(0);
            self.sequence(row.get("body").unwrap_or(&empty), depth + 1, flow)?;
            let otherwise: &[Value] = row["otherwise"].as_array().map_or(&[], Vec::as_slice);
            if !otherwise.is_empty() {
                end.push(self.jump());
            }
            self.patch(no, self.pc())?;
            if otherwise.len() == 1 && otherwise[0]["op"] == "if" {
                self.enter(depth)?;
                row = &otherwise[0];
                continue;
            }
            if !otherwise.is_empty() {
                self.sequence(&row["otherwise"], depth + 1, flow)?;
            }
            break;
        }
        self.patch_all(&end, self.pc())
    }

    fn stack_value(&mut self, value: &Value, depth: u8) -> Result<Binding> {
        if let Some(binding @ Binding::Enum { .. }) = text(value, "param")
            .and_then(|name| self.bindings.get(name))
            .copied()
        {
            return Ok(binding);
        }
        if value.get("variant").is_some() {
            let member = find_member(self.unit, value)?;
            if !member.flags {
                let args = variant_args(value)?;
                if args.len() != member.fields.len() {
                    return Err(format!(
                        "{}::{} takes {} payload values",
                        member.name,
                        member.key,
                        member.fields.len()
                    ));
                }
                let register = self.reserve(member.width)?;
                self.expression(&Value::from(member.tag), 0, depth + 1)?;
                self.calc(register, "copy", 0, 0);
                for (index, (arg, expected)) in args.iter().zip(member.fields).enumerate() {
                    let actual = self.expression(arg, 0, depth + 1)?;
                    self.coerce(
                        actual,
                        variant_type(expected)?,
                        &format!("{}::{} payload", member.name, member.key),
                        0,
                    )?;
                    self.calc(register + 1 + index as u8, "copy", 0, 0);
                }
                return Ok(Binding::Enum {
                    member_type: member.identity,
                    register,
                });
            }
        }
        let ty = self.expression(value, 0, depth + 1)?;
        let register = self.reserve(1)?;
        self.calc(register, "copy", 0, 0);
        Ok(Binding::Scalar(ty, register))
    }

    fn match_value(&mut self, row: &Value, depth: u8, flow: &mut Flow) -> Result<()> {
        let arms = row["arms"]
            .as_array()
            .filter(|arms| !arms.is_empty())
            .ok_or("Add at least one match arm")?;
        let stack = self.stack;
        let subject = &row["subject"];
        let binding = text(subject, "param")
            .and_then(|name| self.bindings.get(name))
            .copied();
        let binding = if let Some(binding) = binding {
            binding
        } else if subject.get("variant").is_some() && !find_member(self.unit, subject)?.flags {
            self.stack_value(subject, depth)?
        } else {
            let ty = self.expression(subject, 0, depth + 1)?;
            let identity = if ty == Type::Boolean {
                0.into()
            } else {
                ty.default_value()
            };
            self.expression(&identity, 1, depth + 1)?;
            let subject = self.reserve(1)?;
            self.calc(subject, "add", 0, 1);
            Binding::Scalar(ty, subject)
        };
        let register = match binding {
            Binding::Scalar(_, register) | Binding::Enum { register, .. } => register,
        };
        let mut end = Vec::new();
        for (index, arm) in arms.iter().enumerate() {
            self.enter(depth)?;
            if arm["patterns"].is_null() {
                if index + 1 != arms.len() {
                    return Err("The wildcard arm must come last".into());
                }
                self.sequence(&arm["body"], depth + 1, flow)?;
                break;
            }
            let patterns = arm["patterns"]
                .as_array()
                .filter(|patterns| !patterns.is_empty())
                .ok_or("Supply a match pattern or _")?;
            let old_bindings = self.bindings.clone();
            let mut matches = Vec::new();
            let mut next = 0;
            for (index, pattern) in patterns.iter().enumerate() {
                match binding {
                    Binding::Enum { member_type, .. } => {
                        let member = find_member(self.unit, pattern)?;
                        if member.identity != member_type {
                            return Err("Match the same enum type as the subject".into());
                        }
                        let args = variant_args(pattern)?;
                        if args.len() != member.fields.len() {
                            return Err(format!(
                                "Pattern {} needs {} payload bindings",
                                member.key,
                                member.fields.len()
                            ));
                        }
                        let mut names = std::collections::HashSet::new();
                        for (index, (arg, expected)) in args.iter().zip(member.fields).enumerate() {
                            let name = text(arg, "param")
                                .filter(|name| variable_name(name))
                                .ok_or("Use a name or _ to bind an enum field")?;
                            if name == "_" {
                                continue;
                            }
                            if patterns.len() != 1 || !names.insert(name) {
                                return Err("Use unique bindings in a single enum pattern".into());
                            }
                            self.bindings.insert(
                                name.into(),
                                Binding::Scalar(
                                    variant_type(expected)?,
                                    register + 1 + index as u8,
                                ),
                            );
                        }
                        self.expression(&Value::from(member.tag), 0, depth + 1)?;
                    }
                    Binding::Scalar(ty, _) => {
                        if self.expression(pattern, 0, depth + 1)? != ty {
                            return Err(format!(
                                "Match patterns must have the same type as the matched value ({})",
                                ty.name()
                            ));
                        }
                    }
                }
                self.calc(0, "equal", register, 0);
                next = self.branch(0);
                if index + 1 < patterns.len() {
                    matches.push(self.jump());
                    self.patch(next, self.pc())?;
                }
            }
            self.patch_all(&matches, self.pc())?;
            self.sequence(&arm["body"], depth + 1, flow)?;
            self.bindings = old_bindings;
            if index + 1 < arms.len() {
                end.push(self.jump());
            }
            self.patch(next, self.pc())?;
        }
        self.stack = stack;
        self.patch_all(&end, self.pc())
    }

    fn loop_block(&mut self, row: &Value, op: &str, depth: u8, flow: &mut Flow) -> Result<()> {
        let mut exit = Vec::new();
        let stack = self.stack;
        let previous_contact = self.contact;
        let previous_each = self.each;
        let old_bindings = self.bindings.clone();
        let mut counter = None;
        let mut step = None;
        let start;
        match op {
            "while" => {
                start = self.pc();
                let ty = self.expression(
                    row.get("condition").unwrap_or(&Value::Bool(false)),
                    0,
                    depth + 1,
                )?;
                self.coerce(ty, Type::Boolean, "while", 0)?;
                exit.push(self.branch(0));
            }
            "repeat" => {
                let default = Value::from(1);
                let ty = self.expression(row.get("times").unwrap_or(&default), 0, depth + 1)?;
                self.coerce(ty, Type::Integer, "repeat", 0)?;
                self.expression(&Value::from(0), 1, depth + 1)?;
                let count = self.reserve(1)?;
                self.calc(count, "add", 0, 1);
                start = self.pc();
                self.expression(&Value::from(0), 0, depth + 1)?;
                self.calc(0, "less", 0, count);
                exit.push(self.branch(0));
                counter = Some(count);
            }
            "for_range" => {
                let name = text(row, "name")
                    .filter(|name| variable_name(name) && *name != "_")
                    .ok_or("Choose a loop counter name")?;
                let first = self.reserve(4)?;
                let (last, delta, ascending) = (first + 1, first + 2, first + 3);
                for (register, key, fallback, label) in [
                    (first, "first", 1, "For start"),
                    (last, "last", 10, "For end"),
                    (delta, "step", 1, "For step"),
                ] {
                    let fallback = Value::from(fallback);
                    let ty = self.expression(
                        row.get(key)
                            .filter(|value| !value.is_null())
                            .unwrap_or(&fallback),
                        0,
                        depth + 1,
                    )?;
                    self.coerce(ty, Type::Integer, label, 0)?;
                    self.calc(register, "copy", 0, 0);
                }
                exit.push(self.branch(delta));
                self.expression(&Value::from(0), 0, depth + 1)?;
                self.calc(ascending, "greater", delta, 0);
                start = self.pc();
                let descending = self.branch(ascending);
                self.calc(0, "less_equal", first, last);
                let tested = self.jump();
                self.patch(descending, self.pc())?;
                self.calc(0, "greater_equal", first, last);
                self.patch(tested, self.pc())?;
                exit.push(self.branch(0));
                self.bindings
                    .insert(name.into(), Binding::Scalar(Type::Integer, first));
                counter = Some(first);
                step = Some(delta);
            }
            "for_contact" => {
                let cursor = REGISTERS - self.stack - 1;
                self.expression(&Value::from(0), cursor, depth + 1)?;
                self.reserve(1)?;
                self.contact = Some(cursor);
                start = self.pc();
                self.bytes(&[ENTITY_QUERY, cursor, 24, cursor, cursor]);
                exit.push(self.branch(cursor));
            }
            "for_entity" => {
                let by = text(row, "by").unwrap_or_default();
                let code = match by {
                    "players" => 9,
                    "clones_of" => 6,
                    "of_type" | "with_tag" => {
                        let scope = match text(row, "clones").unwrap_or("all") {
                            "all" => 0,
                            "non_clones" => 1,
                            "clones" => 2,
                            _ => return Err("Choose an entity group and clone scope".into()),
                        };
                        if by == "of_type" { scope } else { 3 + scope }
                    }
                    _ => return Err("Choose an entity group and clone scope".into()),
                };
                let room = self.reserve(4)?;
                let (cursor, limit, key) = (room + 3, room + 2, room + 1);
                if by == "players" {
                    self.expression(&Value::from(0), 0, depth + 1)?;
                } else {
                    let ty = self.expression(&row["match"], 0, depth + 1)?;
                    self.coerce(
                        ty,
                        if by == "clones_of" {
                            Type::Integer
                        } else {
                            Type::String
                        },
                        "Entity selector",
                        0,
                    )?;
                }
                self.bytes(&[157, 7, cursor, limit, key, room, 0]);
                self.each = Some(cursor);
                start = self.pc();
                self.bytes(&[157, code, cursor, limit, key, room, 0]);
                exit.push(self.branch(cursor));
            }
            _ => unreachable!(),
        }
        flow.loops.push(Loop::default());
        let empty = json!([]);
        self.sequence(row.get("body").unwrap_or(&empty), depth + 1, flow)?;
        let targets = flow.loops.pop().expect("loop targets exist");
        if let Some(counter) = counter {
            self.patch_all(&targets.continues, self.pc())?;
            if let Some(step) = step {
                self.calc(counter, "add", counter, step);
            } else {
                self.expression(&Value::from(1), 0, depth + 1)?;
                self.calc(counter, "subtract", counter, 0);
            }
        } else {
            self.patch_all(&targets.continues, start)?;
        }
        let back = self.jump();
        self.patch(back, start)?;
        self.patch_all(&exit, self.pc())?;
        self.patch_all(&targets.breaks, self.pc())?;
        self.stack = stack;
        self.contact = previous_contact;
        self.each = previous_each;
        self.bindings = old_bindings;
        Ok(())
    }

    fn command(&mut self, row: &Value, op: &str, depth: u8) -> Result<()> {
        validation::scope(op, self.scope)?;
        validation::command(op, row, self.references)?;
        self.usage.command(op, row);
        let command = instructions()
            .blocks
            .get(op)
            .ok_or_else(|| format!("Unknown block: {op}"))?;
        let opcode = command
            .opcode
            .ok_or_else(|| format!("Operation needs the native project registry: {op}"))?;
        if matches!(op, "set_room_music" | "set_room_ambience") {
            let track = text(row, "sound").unwrap_or_default();
            let playback = text(row, "playback").unwrap_or("keep_playing");
            if track.encode_utf16().count() > 96 {
                return Err("Choose audio from Assets".into());
            }
            let track = self.named(track);
            if playback == "restart" {
                self.bytes(&[154]);
                self.word(track);
                self.bytes(&[u8::from(op == "set_room_ambience")]);
            } else if playback == "keep_playing" {
                self.bytes(&[opcode]);
                self.word(track);
            } else {
                return Err("Choose keep_playing or restart for the track".into());
            }
            return Ok(());
        }

        let fields = if op == "set_room_exit" && !exit_mode(row) {
            &command.fields[..2]
        } else {
            &command.fields[..]
        };
        let opcode = if op == "set_room_exit" && exit_mode(row) { 169 } else { opcode };
        let message = instructions().message_inputs.get(op);
        let dynamic = message.is_some_and(|key| {
            let value = row
                .get(key)
                .filter(|value| !value.is_null())
                .unwrap_or(&command.fields[0].fallback);
            !value
                .as_str()
                .is_some_and(|value| value.encode_utf16().count() <= 96)
        });
        let collection_type = self.collection_command(row, op)?;
        let mut operands = Vec::with_capacity(command.fields.len());
        for (index, field) in fields.iter().enumerate() {
            let provided = row.get(&field.name);
            if provided.is_some_and(Value::is_null) && !field.optional {
                return Err(format!("None requires an optional input: {}", field.name));
            }
            let fallback;
            let value = if let Some(value) = provided.filter(|value| !value.is_null()) {
                value
            } else if self.pixel_units {
                fallback = physics_default(op, &field.name, &field.fallback);
                &fallback
            } else {
                &field.fallback
            };
            let register = index as u8;
            let kind = field.kind.as_str().unwrap_or_default();
            if matches!(
                kind,
                "value" | "number" | "integer" | "real" | "boolean" | "string"
            ) {
                let ty = self.expression(value, register, depth + 1)?;
                if field.name == "entity" {
                    self.coerce(ty, Type::Integer, "entity", register)?;
                } else if kind == "number" {
                    if !ty.numeric() {
                        return Err(format!("{} requires a numeric value", field.name));
                    }
                } else {
                    let expected = if kind == "value" {
                        collection_type.ok_or("Choose a property with a scalar type")?
                    } else {
                        Type::parse(kind)?
                    };
                    self.coerce(ty, expected, &field.name, register)?;
                }
                operands.push(u16::from(register));
            } else if dynamic && message == Some(&field.name) {
                let ty = self.expression(value, register, depth + 1)?;
                self.coerce(ty, Type::String, &field.name, register)?;
                operands.push(u16::from(register));
            } else {
                let value_allowed = kind == "text"
                    && value.as_str().is_some_and(|text| {
                        field.name == "field" || text.encode_utf16().count() <= 96
                    })
                    || field
                        .kind
                        .as_array()
                        .is_some_and(|choices| choices.contains(value));
                let value = value
                    .as_str()
                    .filter(|_| value_allowed)
                    .ok_or_else(|| format!("Invalid block value for {}", field.name))?;
                if field.name == "component" && !variable_name(value) {
                    return Err("Use letters, digits, or underscores for a tag, starting with a letter or underscore".into());
                }
                operands.push(self.named(value));
            }
        }
        if dynamic {
            self.bytes(&[MESSAGE, opcode, operands[0] as u8]);
            self.word(*operands.get(1).unwrap_or(&0));
            self.word(*operands.get(2).unwrap_or(&0));
        } else {
            self.bytes(&[opcode]);
            for operand in operands {
                self.word(operand);
            }
        }
        Ok(())
    }
}

fn variant_args(value: &Value) -> Result<&[Value]> {
    value["args"]
        .as_array()
        .map(Vec::as_slice)
        .ok_or("Invalid type member".into())
}

fn variant_type(value: &Value) -> Result<Type> {
    match value.as_str() {
        Some("integer") => Ok(Type::Integer),
        Some("real") => Ok(Type::Real),
        Some("boolean") => Ok(Type::Boolean),
        _ => Err("Use integer, real, or boolean fields in enum variants".into()),
    }
}

fn find_member<'a>(unit: &'a Value, value: &'a Value) -> Result<Member<'a>> {
    let Some([name, key]) = value["variant"].as_array().map(Vec::as_slice) else {
        return Err("Invalid type member".into());
    };
    let name = name.as_str().ok_or("Invalid type member")?;
    let key = key.as_str().ok_or("Invalid type member")?;
    let definition = &unit["types"][name];
    let flags = match definition["kind"].as_str() {
        Some("enum") => false,
        Some("bitflags") => true,
        _ => return Err(format!("Unknown type member {name}::{key}")),
    };
    let members = definition["members"]
        .as_object()
        .ok_or_else(|| format!("Invalid enum or bitflags declaration: {name}"))?;
    let limit = if flags { 53 } else { 64 };
    if members.is_empty() || members.len() > limit {
        return Err(format!("{name}: choose 1–{limit} members"));
    }
    let (tag, (_, fields)) = members
        .iter()
        .enumerate()
        .find(|(_, (candidate, _))| *candidate == key)
        .ok_or_else(|| format!("Unknown type member {name}::{key}"))?;
    let fields = fields
        .as_array()
        .filter(|fields| fields.len() <= if flags { 0 } else { 8 })
        .ok_or_else(|| {
            format!(
                "{name}::{key}: use up to eight integer, real, or boolean fields in enum variants"
            )
        })?;
    let payload = members
        .values()
        .filter_map(Value::as_array)
        .map(Vec::len)
        .max()
        .unwrap_or(0)
        .min(8);
    let identity = std::ptr::from_ref(definition).addr();
    Ok(Member {
        name,
        key,
        tag: tag as i64,
        flags,
        identity,
        width: payload as u8 + 1,
        fields,
    })
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn index(values: &[String], name: &str) -> Option<usize> {
    values.iter().position(|value| value == name)
}

fn signature<'a>(values: &'a [Signature], name: &str) -> Option<(u8, &'a Signature)> {
    values
        .iter()
        .enumerate()
        .find(|(_, (candidate, _, _))| candidate == name)
        .map(|(index, signature)| (index as u8, signature))
}

fn pool<T: PartialEq>(values: &mut Vec<T>, value: T) -> u16 {
    if let Some(index) = values.iter().position(|existing| existing == &value) {
        return index as u16;
    }
    let index = values.len();
    values.push(value);
    index as u16
}

fn unary_math(op: &str) -> bool {
    matches!(
        op,
        "abs"
            | "to_real"
            | "to_integer"
            | "floor"
            | "ceil"
            | "round"
            | "trunc"
            | "sqrt"
            | "sin"
            | "cos"
            | "tan"
            | "asin"
            | "acos"
            | "atan"
            | "log"
            | "exp"
    )
}

fn physics_default(op: &str, key: &str, value: &Value) -> Value {
    let force = matches!(op, "force" | "force_entity" | "impulse" | "push_entity")
        && matches!(key, "x" | "y")
        || op == "jump_force" && key == "force";
    let distance = key == "speed"
        && matches!(op, "walk" | "jump" | "chase" | "fire" | "fire_projectile")
        || matches!(op, "velocity" | "entity_velocity") && matches!(key, "x" | "y")
        || op == "set_room_gravity" && key == "gravity";
    if !force && !distance {
        return value.clone();
    }
    let scale = if force { 24_i64.pow(3) } else { 24 };
    if let Some(value) = value.as_i64() {
        return Value::from(value * scale);
    }
    if let Some(value) = value["real"].as_f64() {
        return json!({"real":value * scale as f64});
    }
    if let Some(value) = value.as_f64() {
        return Value::from(value * scale as f64);
    }
    value.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::parse_script;

    fn tick(source: &str) -> Program {
        let unit = parse_script(source).unwrap();
        compile_events(&unit, false)
            .unwrap()
            .remove("tick")
            .unwrap()
    }

    #[test]
    fn room_exit_mode_uses_compatible_bytecode_for_the_seamless_default() {
        let default = tick("on tick\n set_room_exit(\"right\", \"stage\")\nend");
        let seamless = tick("on tick\n set_room_exit(\"right\", \"stage\", true)\nend");
        let normal = tick("on tick\n set_room_exit(\"right\", \"stage\", false)\nend");
        assert_eq!(default.code, [168, 0, 0, 1, 0]);
        assert_eq!(default.code, seamless.code);
        assert!(normal.code.ends_with(&[169, 0, 0, 1, 0, 2, 0]));
    }

    #[test]
    fn compiles_unary_minus_using_existing_multiplication() {
        let source = "on tick\n global_real.a = -(0.25)\n global.b = -global.count * 2\nend";
        let parsed = parse_script(source).unwrap();
        let formatted = crate::format::format_script(&parsed).unwrap();
        assert_eq!(parse_script(&formatted).unwrap(), parsed);
        let program = tick(source);
        assert!(program.code.windows(5).any(|op| op == [13, 0, 2, 0, 1]));
        assert!(program.integers.contains(&-1));
        assert_eq!(program.reals, ["0.25"]);
    }

    #[test]
    fn links_static_variables_to_the_defining_module() {
        let script = parse_script(
            "use first\nuse second\non tick\nstatic.count = 5\nfirst.bump()\nsecond.bump()\nend",
        ).unwrap();
        let module = parse_script("proc bump()\nchange static.count by 1\nend").unwrap();
        let modules = Map::from_iter([("first".into(), module.clone()), ("second".into(), module)]);
        let events = compile_linked_events(&script, &modules, false).unwrap();
        assert_eq!(events["tick"].names, [
            "@static.6:script:count", "@static.12:module:first:count", "@static.13:module:second:count",
        ]);
    }

    #[test]
    fn compiles_sign_reporter_for_integers_and_reals() {
        let program = tick("on tick\n global.a = math.sign(42)\n global.b = math.sign(0.25)\nend");
        assert_eq!(
            program.code.windows(3).filter(|bytes| *bytes == [REPORTER, 0, 40]).count(),
            2,
        );
        assert_eq!(program.integers, [42]);
        assert_eq!(program.reals, ["0.25"]);

        let invalid = parse_script("on tick\n global.a = math.sign(true)\nend").unwrap();
        assert!(compile_events(&invalid, false).is_err());
    }

    #[test]
    fn edge_ahead_reporter_requires_runtime_48() {
        let unit = parse_script("on tick\n local_bool.edge = physics.edge_ahead(entity.id, \"left\", 4)\nend").unwrap();
        let compiled = compile_with_scope(&unit, &Map::new(), true, None).unwrap();
        assert_eq!(compiled.usage.command_abi, 48);
        assert!(compiled.events["tick"].code.windows(3).any(|op| op == [REPORTER, 0, 41]));
    }

    #[test]
    fn emits_typed_operations_and_explicit_truth_comparisons() {
        let program = tick(
            "on tick\n if entity.x\n global_real.pos = math.sin(2) + 0.5\n else\n flag.alive = 4\n end\nend",
        );
        assert_eq!(
            program.code,
            [
                11, 0, 5, 1, 0, 10, 1, 0, 0, 13, 0, 11, 0, 1, 14, 0, 49, 0, 10, 0, 1, 0, 13, 0, 17,
                0, 0, 13, 0, 23, 0, 0, 17, 1, 0, 0, 13, 0, 0, 0, 1, 12, 10, 0, 0, 0, 15, 67, 0, 10,
                0, 2, 0, 10, 1, 0, 0, 13, 0, 11, 0, 1, 12, 2, 1, 0, 0,
            ]
        );
        assert_eq!(program.names, ["real.pos", "alive"]);
        assert_eq!(program.integers, [0, 2, 4]);
        assert_eq!(program.reals, ["0.5"]);
    }

    #[test]
    fn inlines_calls_and_typed_routine_arguments() {
        let program = tick(
            "on tick\n move(2)\nend\nproc move(speed)\n velocity(wave(speed), 0)\n return\nend\ndef wave(speed: real)\n return speed * 1.5\nend",
        );
        assert_eq!(
            program.code,
            [
                10, 0, 0, 0, 13, 0, 17, 0, 0, 17, 1, 0, 0, 13, 0, 2, 0, 1, 10, 1, 1, 0, 6, 0, 0, 1,
                0, 15, 30, 0
            ]
        );
        assert_eq!(program.integers, [2, 0]);
        assert_eq!(program.reals, ["1.5"]);
    }

    #[test]
    fn assigns_enum_payload_registers_and_matches_tags() {
        let program = tick(
            "enum Hit { soft, hard(real) }\non tick\n let impact = Hit::hard(2)\n match impact {\n Hit::hard(speed) => {\n velocity(speed, 0)\n },\n _ => {\n velocity(0, 0)\n }\n }\nend",
        );
        assert_eq!(
            program.code,
            [
                10, 0, 0, 0, 13, 62, 41, 0, 0, 10, 0, 1, 0, 13, 0, 17, 0, 0, 13, 63, 41, 0, 0, 10,
                0, 0, 0, 13, 0, 5, 62, 0, 14, 0, 53, 0, 13, 0, 41, 63, 63, 10, 1, 2, 0, 6, 0, 0, 1,
                0, 15, 66, 0, 10, 0, 2, 0, 10, 1, 2, 0, 6, 0, 0, 1, 0,
            ]
        );
        assert_eq!(program.integers, [1, 2, 0]);
    }
}

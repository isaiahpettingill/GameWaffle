//! Load game declarations and build the compiler context shared by rooms and entities.

use crate::{
    bytecode::{CompiledScript, References, ScriptRegistry, compile_for_project},
    collections::{self, Aliases, Schema},
    expression::{script_name_error, variable_name},
    initial::Scope,
    modules::load_modules,
    project::{Error, ProjectStore},
    shader::{self, Definitions},
    source::{Source, read_script},
};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

type Object = Map<String, Value>;
type Result<T> = std::result::Result<T, Error>;

const BUTTONS: [&str; 8] = ["up", "down", "left", "right", "a", "b", "x", "menu"];

pub struct GameDeclarations {
    pub source: Option<Source>,
    v3: bool,
    pub name: String,
    pub save_id: String,
    pub pixel_units: bool,
    pub collider_mass: bool,
    pub group_camera: Option<bool>,
    pub flags: Object,
    pub legacy_globals: Object,
    pub initial_globals: BTreeMap<String, String>,
    pub constants: Object,
    pub events: Object,
    pub controls: Object,
    pub menus: Object,
    pub localization: Localization,
    pub schema: Schema,
    pub aliases: Aliases,
    pub startup: Option<CompiledScript>,
    pub shaders: Definitions,
    pub(crate) unavailable_shaders: BTreeMap<String, String>,
    references: References,
}

impl GameDeclarations {
    pub fn load(project: &Value, store: &ProjectStore) -> Result<Self> {
        Self::load_with_fallbacks(project, store, false)
    }

    pub(crate) fn load_with_fallbacks(project: &Value, store: &ProjectStore, tolerate: bool) -> Result<Self> {
        let explicit = project["gameScript"].as_str();
        let mut source = read_script(
            store,
            explicit.unwrap_or("scripts/game.ws"),
            explicit.is_none().then_some("scripts/game.cbor"),
        )?;
        if let Some(source) = &mut source {
            for group in ["controls", "menus"] {
                if source.unit["declarations"].get(group).is_none()
                    && project[group]
                        .as_object()
                        .is_some_and(|values| !values.is_empty())
                {
                    source.unit["declarations"][group] = project[group].clone();
                }
            }
        }
        let unit = source.as_ref().map(|source| &source.unit);
        let declarations = unit
            .map(|unit| &unit["declarations"])
            .unwrap_or(&Value::Null);
        let mut collection_input = unit.map(|unit| unit["collections"].clone()).unwrap_or(Value::Null);
        if project["scriptRuntime"] == "v3" {
            let classes=module_classes(store)?;
            for (name,fields) in classes {
                if collection_input["types"].get(&name).is_some() {
                    return Err(format!("Object type already declared by module {name}").into());
                }
                collection_input["types"][&name]=fields;
                let expected=serde_json::json!([name]);
                if collection_input["inventories"].get(&name).is_some_and(|value|value!=&expected) {
                    return Err(format!("The class inventory {name} must contain only {name}").into());
                }
                collection_input["inventories"][name]=expected;
            }
        }
        let schema = Schema::validate(&collection_input)?;
        let legacy_globals = object(&project["variables"], "game variable")?;
        let flags = merge(
            object(&project["flags"], "flag")?,
            &declarations["flags"],
            "flag",
        )?;
        audit_variables(&legacy_globals, false)?;
        audit_variables(&flags, true)?;
        let globals = object(&declarations["globals"], "global")?;
        let initial_globals = compile_initial_globals(&globals)?;
        let items = object(&project["items"], "item")?;
        let aliased_globals = merge(legacy_globals.clone(), &declarations["globals"], "global")?;
        let aliases = collections::aliases(&aliased_globals, &flags, &items);
        let events = merge(
            object(&project["events"], "event")?,
            &declarations["events"],
            "event",
        )?;
        if events.len() > 256
            || events.iter().any(|(id, label)| {
                !variable_name(id)
                    || !label.as_str().is_some_and(|label| {
                        !label.trim().is_empty() && label.encode_utf16().count() <= 100
                    })
            })
        {
            return Err("Use up to 256 named events in the Game script".into());
        }
        let localization =
            Localization::compile(&project["localization"], &declarations["resources"])?;
        let menus = compile_menus(
            declarations.get("menus").unwrap_or(&project["menus"]),
            &localization,
        )?;
        let controls =
            compile_inputs(declarations.get("controls").unwrap_or(&project["controls"]))?;
        let pixel_units = project["physicsUnits"] == "pixels";
        let collider_mass = match project["physicsModel"].as_str() {
            Some("collider") => true,
            Some("legacy") | None
                if project["physicsModel"].is_null() || project["physicsModel"] == "legacy" =>
            {
                false
            }
            _ => return Err("Choose a supported physics model".into()),
        };
        let constants = object(
            unit.map(|unit| &unit["constants"]).unwrap_or(&Value::Null),
            "constant",
        )?;
        if constants.len() > 128 {
            return Err("Use up to 128 constants per script".into());
        }
        let keys = |key: &str| {
            project[key]
                .as_object()
                .into_iter()
                .flat_map(|entries| entries.keys().cloned())
                .collect()
        };
        let mut fonts: std::collections::BTreeSet<_> = keys("bitfonts");
        fonts.insert("builtin".into());
        let resources = localization
            .tables
            .get(&localization.default)
            .and_then(Value::as_object)
            .into_iter()
            .flat_map(|entries| entries.keys().cloned())
            .collect();
        let references = References {
            rooms: keys("rooms"),
            sprites: keys("sprites"),
            tiles: keys("tiles"),
            sounds: keys("audio"),
            items: keys("items"),
            fonts,
            events: events.keys().cloned().collect(),
            controls: controls.keys().cloned().collect(),
            menus: menus.keys().cloned().collect(),
            flags: flags.keys().cloned().collect(),
            resources,
        };
        let mut unavailable_shaders = BTreeMap::new();
        let mut declarations = Self {
            source: None,
            v3: project["scriptRuntime"] == "v3",
            name: project["name"].as_str().unwrap_or("GameWaffle game").into(),
            save_id: project["saveId"]
                .as_str()
                .or(project["name"].as_str())
                .unwrap_or("GameWaffle game")
                .into(),
            pixel_units,
            collider_mass,
            group_camera: if unit.is_some() {
                None
            } else {
                project["camera"]["groupCamera"].as_bool()
            },
            flags,
            legacy_globals,
            initial_globals,
            constants,
            events,
            controls,
            menus,
            localization,
            schema,
            aliases,
            startup: None,
            shaders: shader::load_with_fallbacks(project, store, tolerate.then_some(&mut unavailable_shaders))?,
            unavailable_shaders,
            references,
        };
        declarations.startup = source.as_ref()
            .map(|source| declarations.compile(&source.debug_unit(), store, Scope::Game, "game"))
            .transpose()?;
        declarations.source = source;
        Ok(declarations)
    }

    pub fn compile(
        &self,
        unit: &Value,
        store: &ProjectStore,
        scope: Scope,
        static_owner: &str,
    ) -> Result<CompiledScript> {
        let modules = load_modules(unit, store)?;
        self.compile_linked(unit, &modules, scope, static_owner)
    }

    pub fn validate_module(&self, id: &str, store: &ProjectStore) -> Result<()> {
        let modules = load_modules(&serde_json::json!({"imports":[id]}), store)?;
        let unit = &modules[id];
        if (!unit["collections"].is_null() && !self.v3)
            || unit["declarations"].as_object().is_some_and(|groups| {
                groups
                    .values()
                    .any(|group| group.as_object().is_some_and(|entries| !entries.is_empty()))
            })
        {
            return Err("Move game declarations into the Game script".into());
        }
        if self.v3 { module_class(id,unit)?; }
        self.compile_with_scope(unit, &modules, None, &format!("module:{id}"))?;
        Ok(())
    }

    pub fn compile_linked(
        &self,
        unit: &Value,
        modules: &Object,
        scope: Scope,
        static_owner: &str,
    ) -> Result<CompiledScript> {
        self.compile_with_scope(unit, modules, Some(scope), static_owner)
    }

    fn compile_with_scope(
        &self,
        unit: &Value,
        modules: &Object,
        scope: Option<Scope>,
        static_owner: &str,
    ) -> Result<CompiledScript> {
        let legacy_unit;
        let legacy_modules;
        let (legacy, linked) = if self.v3 {
            legacy_unit = legacy_v3_unit(unit)?;
            legacy_modules = modules.iter().map(|(name,unit)|Ok((name.clone(),legacy_v3_unit(unit)?))).collect::<Result<Object>>()?;
            (&legacy_unit, &legacy_modules)
        } else {
            if std::iter::once(unit).chain(modules.values()).any(|unit| unit["routines"].as_object().is_some_and(|routines|routines.values().any(|r|!r["returnType"].is_null()))) {
                return Err("Multi-statement functions require V3".into());
            }
            (unit, modules)
        };
        #[allow(unused_mut)]
        let mut compiled = compile_for_project(
            legacy,
            linked,
            ScriptRegistry {
                pixel_units: self.pixel_units,
                scope,
                static_owner,
                schema: &self.schema,
                aliases: &self.aliases,
                global_constants: &self.constants,
                shaders: Some(&self.shaders),
                unavailable_shaders: Some(&self.unavailable_shaders),
                references: Some(&self.references),
            },
        )?;
        if self.v3 {
            let aliases: Object = self.aliases.iter().map(|(name, fields)| {
                let fields: Object = fields.iter().map(|(key, alias)| {
                    let mut value = serde_json::json!({"name":alias.name,"type":alias.kind});
                    if let Some(scope) = alias.scope { value["scope"] = scope.into(); }
                    (key.clone(),value)
                }).collect();
                (name.clone(),Value::Object(fields))
            }).collect();
            let mut collections = serde_json::json!({"types":self.schema.types,"inventories":self.schema.inventories,"arrays":self.schema.arrays});
            if let Some(game) = &self.schema.game { collections["game"] = game.clone().into(); }
            if let Some(players) = &self.schema.players { collections["players"] = players.clone().into(); }
            let shaders: Object = self.shaders.iter().map(|(key, shader)| (key.clone(),Value::Object(shader.descriptor.clone()))).collect();
            let registry = serde_json::json!({
                "v3":true,"pixelUnits":self.pixel_units,"staticOwner":static_owner,"constants":self.constants,
                "collections":collections,"propertyAliases":aliases,"shaders":shaders,
                "gameScript":scope==Some(Scope::Game),"roomScript":matches!(scope,Some(Scope::Game|Scope::Room)),
                "tileScript":scope==Some(Scope::Tile),"moduleScript":scope.is_none()
            });
            for (event, program) in &mut compiled.events {
                let source=unit.clone();
                program.v3_job=Some(serde_json::json!({"unit":source,"modules":modules,"registry":registry,"owner":static_owner,"event":event}));
            }
        }
        Ok(compiled)
    }
}

// V3 value-function bodies are compiled by AssemblyScript, not inlined
// into legacy bytecode. Preserve only the scalar signature for metadata.
fn legacy_v3_unit(unit: &Value) -> Result<Value> {
    use std::collections::{BTreeSet, BTreeMap};
    fn calls(value:&Value,out:&mut BTreeSet<String>) {
        match value {
            Value::Object(fields)=>{
                if let Some(name)=value["call"].as_str().or_else(||if value["op"]=="call"{value["name"].as_str()}else{None}) {out.insert(name.into());}
                for value in fields.values(){calls(value,out);}
            }
            Value::Array(values)=>for value in values{calls(value,out);},
            _=>{}
        }
    }
    fn reaches(current:&str,start:&str,graph:&BTreeMap<String,BTreeSet<String>>,seen:&mut BTreeSet<String>)->bool {
        if !seen.insert(current.into()){return false;}
        graph.get(current).is_some_and(|next|next.iter().any(|name|name==start||reaches(name,start,graph,seen)))
    }
    let graph:BTreeMap<String,BTreeSet<String>>=unit["routines"].as_object().into_iter().flatten().map(|(name,routine)|{
        let mut edges=BTreeSet::new();calls(routine,&mut edges);(name.clone(),edges)
    }).collect();
    let mut output=unit.clone();
    if let Some(routines)=output["routines"].as_object_mut() {
        for (name,routine) in routines.iter_mut() {
            if reaches(name,name,&graph,&mut BTreeSet::new()) { return Err(format!("Recursion is not supported: {name}").into()); }
            if let Some(kind)=routine["returnType"].as_str() {
                if routine["body"].is_array(){return Err(format!("Value function {name} must be a single-expression arrow").into());}
                let value=match kind {
                    "integer"=>serde_json::json!(0), "real"=>serde_json::json!({"real":0}),
                    "boolean"=>serde_json::json!(false), "string"=>serde_json::json!(""),
                    _=>return Err("Invalid value function return type".into()),
                };
                let fields=routine.as_object_mut().ok_or("Invalid routine")?;
                fields.remove("body");fields.remove("returnType");fields.insert("result".into(),value);
            }
        }
    }
    Ok(output)
}

/// A class declaration belongs to exactly one module. The record graph is
/// validated as a whole with the game's inventory declarations.
fn module_class(id:&str,unit:&Value)->Result<Option<Value>> {
    let c=&unit["collections"];
    if c.is_null(){return Ok(None);}
    if c["types"].as_object().is_some_and(|types|types.keys().any(|name|name!=id))
        || ["inventories","arrays"].iter().any(|key|c[key].as_object().is_some_and(|m|!m.is_empty()))
        || !c["game"].is_null() || !c["players"].is_null(){
        return Err(format!("A V3 module can only declare its own class: {id}").into());
    }
    Ok(c["types"].get(id).cloned())
}

pub fn module_classes(store:&ProjectStore)->Result<Object> {
    let mut classes=Object::new();
    for path in store.list("")? {
        let Some(id)=path.strip_prefix("scripts/modules/").and_then(|p|p.strip_suffix(".as").or_else(||p.strip_suffix(".ws"))).filter(|id|variable_name(id)) else {continue;};
        let preferred=format!("scripts/modules/{id}.as");let fallback=format!("scripts/modules/{id}.ws");
        let source=read_script(store,&preferred,Some(&fallback))?.ok_or("Missing module source")?;
        if let Some(fields)=module_class(id,&source.unit)?{classes.insert(id.into(),fields);}
    }
    Ok(classes)
}

pub struct Localization {
    pub default: String,
    pub tables: Map<String, Value>,
}

impl Localization {
    fn compile(config: &Value, resources: &Value) -> Result<Self> {
        let mut default = config["locale"].as_str().unwrap_or_default().to_owned();
        let mut tables = object(&config["tables"], "language table")?;
        let resources = object(resources, "resource")?;
        if tables.is_empty() && resources.is_empty() && default.is_empty() {
            return Ok(Self { default, tables });
        }
        if tables.is_empty() && !resources.is_empty() {
            if default.is_empty() {
                default = "en".into();
            }
            tables.insert(default.clone(), Value::Object(resources.clone()));
        } else if !tables.contains_key(&default) {
            return Err("Select a default language".into());
        }
        if tables.len() > 64 {
            return Err("Use up to 64 languages".into());
        }
        let mut default_entries = Map::new();
        for (locale, table) in &tables {
            if !language_code(locale) {
                return Err(format!("Invalid language code: {locale}").into());
            }
            let entries = table
                .as_object()
                .ok_or_else(|| format!("Expected a text table for {locale}"))?;
            for id in entries.keys() {
                default_entries.insert(id.clone(), Value::String(String::new()));
            }
        }
        default_entries.extend(resources);
        default_entries.extend(
            tables[&default]
                .as_object()
                .expect("validated default table")
                .clone(),
        );
        tables.insert(default.clone(), Value::Object(default_entries));
        for entries in tables.values() {
            for (id, translation) in entries.as_object().expect("validated tables") {
                if !variable_name(id)
                    || matches!(id.as_str(), "__proto__" | "constructor" | "prototype")
                {
                    return Err(format!("Add text key to the default language: {id}").into());
                }
                if !translation
                    .as_str()
                    .is_some_and(|translation| translation.len() <= 4096)
                {
                    return Err(format!("Use up to 4096 bytes of text for {id}").into());
                }
            }
        }
        Ok(Self { default, tables })
    }

    pub fn strings(&self, requested: Option<&str>) -> Result<Object> {
        let mut strings = self
            .tables
            .get(&self.default)
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        if let Some(locale) = requested.filter(|locale| *locale != self.default) {
            let overrides = self
                .tables
                .get(locale)
                .and_then(Value::as_object)
                .ok_or_else(|| format!("Unknown language: {locale}"))?;
            strings.extend(overrides.clone());
        }
        Ok(strings)
    }
}

fn language_code(language: &str) -> bool {
    if language.len() > 40 {
        return false;
    }
    let mut parts = language.split('-');
    let root = parts.next().unwrap_or_default();
    (2..=8).contains(&root.len())
        && root.bytes().all(|byte| byte.is_ascii_alphabetic())
        && parts.all(|part| {
            (1..=8).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
}

fn compile_inputs(value: &Value) -> Result<Object> {
    let mut controls: Object = BUTTONS
        .into_iter()
        .enumerate()
        .map(|(index, name)| (name.into(), Value::from(1 << index)))
        .collect();
    let bindings = object(value, "input action")?;
    if bindings.len() > 64 {
        return Err("Use up to 64 input actions.".into());
    }
    for (id, keys) in bindings {
        let error = || format!("Invalid input action: {id}");
        if !variable_name(&id) || controls.contains_key(&id) {
            return Err(error().into());
        }
        let keys = keys
            .as_array()
            .filter(|keys| !keys.is_empty())
            .ok_or_else(error)?;
        let mut mask = 0;
        for value in keys {
            let button = value
                .as_str()
                .and_then(|button| BUTTONS.iter().position(|key| *key == button))
                .ok_or_else(error)?;
            mask |= 1 << button;
        }
        controls.insert(id, Value::from(mask));
    }
    Ok(controls)
}

fn compile_menus(value: &Value, locale: &Localization) -> Result<Object> {
    let mut menus = object(value, "menu")?;
    for (id, menu) in &mut menus {
        let error = || format!("Give menu {id} a title and one to eight options");
        if !variable_name(id) || matches!(id.as_str(), "__proto__" | "constructor" | "prototype") {
            return Err(error().into());
        }
        let title = menu["title"].as_str().ok_or_else(error)?;
        let options = menu["options"]
            .as_array()
            .filter(|options| (1..=8).contains(&options.len()))
            .ok_or_else(error)?;
        for label in std::iter::once(Some(title)).chain(options.iter().map(Value::as_str)) {
            let label = label
                .filter(|label| !label.trim().is_empty() && label.len() <= 256)
                .ok_or_else(|| format!("Invalid label in menu {id}"))?;
            if let Some(key) = label.strip_prefix("text.")
                && locale
                    .tables
                    .get(&locale.default)
                    .and_then(|table| table.get(key))
                    .is_none()
            {
                return Err(format!("Add text key {key} for menu {id}").into());
            }
        }
        let mut definition = Map::from_iter([
            ("title".into(), title.into()),
            ("options".into(), Value::Array(options.clone())),
        ]);
        if menu["fullScreen"] == true {
            definition.insert("fullScreen".into(), true.into());
        }
        *menu = Value::Object(definition);
    }
    Ok(menus)
}

fn compile_initial_globals(values: &Object) -> Result<BTreeMap<String, String>> {
    let mut globals = BTreeMap::new();
    for (name, value) in values {
        if !valid_name(name) {
            return Err(format!("Invalid game global {name:?}").into());
        }
        let kind = collections::literal_type(value)
            .ok_or_else(|| format!("Game global {name:?} requires a literal value"))?;
        let (prefix, text) = match kind {
            "real" => ("real.", collections::literal_string(value)),
            "boolean" => (
                "bool.",
                if value == true {
                    "1".into()
                } else {
                    "0".into()
                },
            ),
            "string" => ("text.", collections::literal_string(value)),
            _ => ("", collections::literal_string(value)),
        };
        globals.insert(format!("{prefix}{name}"), text);
    }
    Ok(globals)
}

fn valid_name(name: &str) -> bool {
    script_name_error(name).is_none()
}

fn audit_variables(values: &Object, flags: bool) -> Result<()> {
    for (name, value) in values {
        if !valid_name(name)
            || if flags {
                !value.is_boolean()
            } else {
                collections::literal_type(value) != Some("integer")
            }
        {
            return Err(format!("Invalid initial value for {name}").into());
        }
    }
    Ok(())
}

fn object(value: &Value, label: &str) -> Result<Object> {
    if value.is_null() {
        return Ok(Map::new());
    }
    value
        .as_object()
        .cloned()
        .ok_or_else(|| format!("Expected {label} declarations").into())
}

fn merge(mut existing: Object, values: &Value, label: &str) -> Result<Object> {
    existing.extend(object(values, label)?);
    Ok(existing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn compiles_the_example_game_startup_and_tick_with_linked_modules() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/climb-ducky-climb");
        let store = ProjectStore::open(&root).unwrap();
        let project: Value = serde_json::from_slice(&store.read("project.json").unwrap()).unwrap();
        let declarations = GameDeclarations::load(&project, &store).unwrap();
        assert_eq!(declarations.initial_globals["run_ticks"], "0");
        assert_eq!(declarations.schema.arrays["ledge_height"], "integer");
        let startup = declarations.startup.unwrap();
        assert!(startup.events.contains_key("game_startup"));
        assert!(startup.events.contains_key("tick"));
    }
}

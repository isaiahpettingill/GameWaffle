//! Load and reflect compiled shader assets for the native project compiler.

mod graph;
pub use graph::{CompiledGraph, compile_graph};

use crate::{
    expression::variable_name,
    project::{Error, ProjectStore},
};
use serde::Serialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, sync::Arc};

type Result<T> = std::result::Result<T, Error>;
pub type Definitions = BTreeMap<String, Shader>;

#[derive(Serialize)]
pub struct Shader {
    #[serde(flatten)]
    pub descriptor: Map<String, Value>,
    #[serde(serialize_with = "binary")]
    spirv: Arc<Vec<u8>>,
}

fn binary<S: serde::Serializer>(
    bytes: &Arc<Vec<u8>>,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    serializer.serialize_bytes(bytes)
}

pub fn preset_definition(id: &str) -> Option<Value> {
    let catalogs: &Value = PRESET_CATALOG
        .get_or_init(|| serde_json::from_str(include_str!("../data/shader-presets.json")).unwrap());
    catalogs.get(id).cloned()
}

static PRESET_CATALOG: std::sync::OnceLock<Value> = std::sync::OnceLock::new();

pub fn load(project: &Value, store: &ProjectStore) -> Result<Definitions> {
    let mut shaders = BTreeMap::new();
    let presets = include_bytes!("../../src/shaders/presets.spv");
    let preset_options: Map<String, Value> =
        serde_json::from_str(include_str!("../data/shader-presets.json"))?;
    let compiled = Arc::new(presets.to_vec());
    let mut reflection = inspect(presets)?;
    for (id, options) in preset_options {
        reflection.extend(
            options
                .as_object()
                .expect("preset descriptor is an object")
                .clone(),
        );
        shaders.insert(
            id,
            Shader {
                descriptor: reflection.clone(),
                spirv: Arc::clone(&compiled),
            },
        );
    }
    if let Some(entries) = project["shaders"].as_object() {
        for (id, shader) in entries {
            let file = shader["source"].as_str().filter(|path| {
                let lower = path.to_ascii_lowercase();
                lower.starts_with("assets/")
                    && (lower.ends_with(".spv") || lower.ends_with(".spirv"))
            });
            let file = file
                .filter(|_| variable_name(id))
                .ok_or_else(|| format!("Choose a SPIR-V asset for shader {id}"))?;
            let bytes = store.read(file)?.into_owned();
            let title = shader["title"].as_str().unwrap_or(id);
            let mut descriptor =
                inspect(&bytes).map_err(|error| format!("Shader {title}: {error}"))?;
            descriptor.insert("title".into(), title.into());
            parameter_defaults(&mut descriptor, &shader["graph"])?;
            shaders.insert(
                id.clone(),
                Shader {
                    descriptor,
                    spirv: Arc::new(bytes),
                },
            );
        }
    }
    Ok(shaders)
}

pub fn inspect(spirv: &[u8]) -> Result<Map<String, Value>> {
    let sha = format!("{:x}", Sha256::digest(spirv));
    let info = gamewaffle_shader_tools::inspect_spirv(spirv)?;
    let mut descriptor: Map<String, Value> = serde_json::from_str(&info)?;
    descriptor.insert("fingerprint".into(), sha.into());
    Ok(descriptor)
}

fn parameter_defaults(descriptor: &mut Map<String, Value>, graph: &Value) -> Result<()> {
    let Some(nodes) = graph["nodes"].as_array() else {
        return Ok(());
    };
    let Some(parameters) = descriptor
        .get_mut("parameters")
        .and_then(Value::as_array_mut)
    else {
        return Ok(());
    };
    for parameter in parameters {
        let Some(node) = nodes.iter().find(|node| {
            node["name"] == parameter["name"]
                && matches!(
                    node["kind"].as_str(),
                    Some("parameter" | "vector_parameter" | "color_parameter")
                )
        }) else {
            continue;
        };
        let value = &node["value"];
        let finite = |value: &Value| {
            value
                .as_f64()
                .is_some_and(|value| value.is_finite() && value.abs() <= 1_000_000.0)
        };
        let defaults = match node["kind"].as_str() {
            Some("parameter") if finite(value) => json!([value]),
            Some("vector_parameter")
                if value
                    .as_array()
                    .is_some_and(|values| values.len() == 2 && values.iter().all(finite)) =>
            {
                value.clone()
            }
            Some("color_parameter") => {
                let hex = value
                    .as_str()
                    .filter(|color| {
                        color.len() == 7
                            && color.starts_with('#')
                            && color[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
                    })
                    .ok_or("Enter a valid color parameter")?;
                let r = u8::from_str_radix(&hex[1..3], 16)?;
                let g = u8::from_str_radix(&hex[3..5], 16)?;
                let b = u8::from_str_radix(&hex[5..7], 16)?;
                json!([
                    f64::from(r) / 255.0,
                    f64::from(g) / 255.0,
                    f64::from(b) / 255.0,
                    1
                ])
            }
            _ => return Err("Enter a valid shader parameter".into()),
        };
        parameter["defaults"] = defaults;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{game::GameDeclarations, initial::Scope, script::parse_script};

    #[test]
    fn reflects_stock_shader_and_emits_an_ordered_room_pipeline() {
        let workspace = tempfile::tempdir().unwrap();
        let store = ProjectStore::open(workspace.path()).unwrap();
        let project = json!({"name":"Shader test"});
        let game = GameDeclarations::load(&project, &store).unwrap();
        let script = parse_script("on init\n apply_shaders\n shader(\"preset:tint\", strength: 30)\n shader(\"preset:scanlines\")\n end\nend").unwrap();
        let compiled = game.compile(&script, &store, Scope::Room).unwrap();
        let program = &compiled.events["init"];
        assert_eq!(compiled.usage.shader_assets.len(), 2);
        assert_eq!(program.names, ["preset:tint", "preset:scanlines"]);
        assert_eq!(program.code[0], 135);
        assert_eq!(&program.code[program.code.len() - 2..], &[138, 0]);
        assert!(game.shaders["preset:tint"].descriptor["wgsl"].is_string());
    }
}

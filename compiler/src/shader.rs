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

#[derive(Clone, Serialize)]
pub struct Shader {
    #[serde(flatten)]
    pub descriptor: Map<String, Value>,
    #[serde(serialize_with = "binary")]
    spirv: Arc<Vec<u8>>,
}

pub(crate) fn ascii_display() -> Result<&'static Shader> {
    static SHADER: std::sync::OnceLock<std::result::Result<Shader, String>> = std::sync::OnceLock::new();
    SHADER.get_or_init(|| {
        let bytes = include_bytes!("../../src/shaders/ascii.spv");
        let mut descriptor = inspect(bytes).map_err(|error| error.to_string())?;
        descriptor.insert("title".into(), "ASCII display".into());
        Ok(Shader { descriptor, spirv: Arc::new(bytes.to_vec()) })
    }).as_ref().map_err(|error| error.clone().into())
}

fn binary<S: serde::Serializer>(
    bytes: &Arc<Vec<u8>>,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    serializer.serialize_bytes(bytes)
}

pub fn preset_definition(id: &str) -> Option<&'static Value> {
    preset_catalog().get(id)
}

fn preset_catalog() -> &'static Map<String, Value> {
    static CATALOG: std::sync::OnceLock<Map<String, Value>> = std::sync::OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str(include_str!("../data/shader-presets.json"))
            .expect("valid shader presets")
    })
}

fn stock_shaders() -> Result<Definitions> {
    static CACHE: std::sync::OnceLock<std::result::Result<Definitions, String>> =
        std::sync::OnceLock::new();
    let shaders = CACHE.get_or_init(|| {
        let presets = include_bytes!("../../src/shaders/presets.spv");
        let compiled = Arc::new(presets.to_vec());
        let reflection = inspect(presets).map_err(|error| error.to_string())?;
        Ok(preset_catalog()
            .iter()
            .map(|(id, options)| {
                let mut descriptor = reflection.clone();
                descriptor.extend(
                    options
                        .as_object()
                        .expect("valid preset descriptor")
                        .clone(),
                );
                (
                    id.clone(),
                    Shader {
                        descriptor,
                        spirv: Arc::clone(&compiled),
                    },
                )
            })
            .collect())
    });
    Ok(shaders.as_ref().map_err(String::clone)?.clone())
}

pub fn load(project: &Value, store: &ProjectStore) -> Result<Definitions> {
    load_with_fallbacks(project, store, None)
}

pub(crate) fn load_with_fallbacks(
    project: &Value, store: &ProjectStore, mut unavailable: Option<&mut BTreeMap<String, String>>,
) -> Result<Definitions> {
    let mut shaders = stock_shaders()?;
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
            let title = shader["title"].as_str().unwrap_or(id);
            let result = if !shader["graph"].is_null() {
                graph_shader(&shader["graph"])
            } else {
                store.read(file).and_then(|bytes| {
                    let bytes = bytes.into_owned();
                    let descriptor = inspect(&bytes)?;
                    Ok(Shader { descriptor, spirv: Arc::new(bytes) })
                })
            };
            let mut definition = match result {
                Ok(definition) => definition,
                Err(error) => {
                    let message = format!("Shader {title}: {error}");
                    if let Some(unavailable) = unavailable.as_mut() {
                        unavailable.insert(id.clone(), message);
                        continue;
                    }
                    return Err(message.into());
                }
            };
            definition.descriptor.insert("title".into(), title.into());
            shaders.insert(id.clone(), definition);
        }
    }
    Ok(shaders)
}

fn graph_shader(graph: &Value) -> Result<Shader> {
    use std::{
        collections::VecDeque,
        sync::{Mutex, OnceLock},
    };
    type GraphCache = VecDeque<([u8; 32], Shader)>;
    static CACHE: OnceLock<Mutex<GraphCache>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(VecDeque::new()));
    let id: [u8; 32] = Sha256::digest(serde_json::to_vec(graph)?).into();
    if let Ok(mut shaders) = cache.lock()
        && let Some(index) = shaders.iter().position(|(key, _)| key == &id)
    {
        let entry = shaders.remove(index).unwrap();
        let shader = entry.1.clone();
        shaders.push_front(entry);
        return Ok(shader);
    }
    let CompiledGraph { spirv, mut preview } = compile_graph(graph)?;
    preview.shift_remove("previewSource");
    let shader = Shader {
        descriptor: preview,
        spirv: Arc::new(spirv),
    };
    if let Ok(mut shaders) = cache.lock() {
        if shaders.len() == 16 {
            shaders.pop_back();
        }
        shaders.push_front((id, shader.clone()));
    }
    Ok(shader)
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
                parameter["color"] = true.into();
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
    fn authored_shader_graph_is_the_compile_source() {
        let directory = tempfile::tempdir().unwrap();
        let store = ProjectStore::open(directory.path()).unwrap();
        let templates: Value =
            serde_json::from_str(include_str!("../data/shader-templates.json")).unwrap();
        let mut project = json!({"shaders":{"test":{"source":"assets/shaders/test.spv","graph":templates["crt"]}}});
        let definitions = load(&project, &store).unwrap();
        assert_eq!(definitions["test"].descriptor["samplesScreen"], true);
        assert_eq!(definitions["test"].descriptor["title"], "test");
        project["shaders"]["test"]["graph"]["output"] = "invalid".into();
        assert!(load(&project, &store).is_err());
    }

    #[test]
    fn reflects_stock_shader_and_emits_an_ordered_room_pipeline() {
        let workspace = tempfile::tempdir().unwrap();
        let store = ProjectStore::open(workspace.path()).unwrap();
        let project = json!({"name":"Shader test"});
        let game = GameDeclarations::load(&project, &store).unwrap();
        let script = parse_script("on init\n apply_shaders\n shader(\"preset:tint\", strength: 30)\n shader(\"preset:scanlines\")\n end\nend").unwrap();
        let compiled = game.compile(&script, &store, Scope::Room, "room:test").unwrap();
        let program = &compiled.events["init"];
        assert_eq!(compiled.usage.shader_assets.len(), 2);
        assert_eq!(program.names, ["preset:tint", "preset:scanlines"]);
        assert_eq!(program.code[0], 135);
        assert_eq!(&program.code[program.code.len() - 2..], &[138, 0]);
        assert!(game.shaders["preset:tint"].descriptor["wgsl"].is_string());
    }
}

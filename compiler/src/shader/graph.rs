//! Compile the shader editor's typed graph to SPIR-V and WebGL preview source.

use super::{Result, inspect, parameter_defaults};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
    sync::OnceLock,
};

#[derive(Deserialize)]
struct Port {
    name: String,
    #[serde(rename = "type")]
    ty: String,
    fallback: Value,
}

#[derive(Deserialize)]
struct Spec {
    label: String,
    #[serde(rename = "type")]
    ty: String,
    ports: Vec<Port>,
    value: Option<String>,
    emit: Option<String>,
}

#[derive(Deserialize)]
struct Node {
    id: String,
    kind: String,
    inputs: Vec<Option<String>>,
    #[serde(default)]
    value: Value,
    name: Option<String>,
}

#[derive(Deserialize)]
struct Graph {
    version: u32,
    nodes: Vec<Node>,
    output: Option<String>,
}

struct Expression {
    ty: String,
    reference: String,
    glsl: String,
    wgsl: String,
}

struct GraphCompiler<'a> {
    catalog: &'static HashMap<String, Spec>,
    nodes: HashMap<&'a str, &'a Node>,
    expressions: HashMap<&'a str, Expression>,
    order: Vec<&'a str>,
    active: HashSet<&'a str>,
    parameters: HashSet<&'a str>,
}

pub struct CompiledGraph {
    pub spirv: Vec<u8>,
    pub preview: Map<String, Value>,
}

static CATALOG: OnceLock<HashMap<String, Spec>> = OnceLock::new();

const NOISE_GLSL: &str = "
float waffle_noise(vec2 point) {
  vec2 cell = floor(point);
  vec2 edge = fract(point);
  vec2 t = edge * edge * (3.0 - 2.0 * edge);
  vec4 hash = fract(sin(vec4(dot(cell, vec2(127.1, 311.7))) + vec4(0.0, 127.1, 311.7, 438.8)) * 43758.5453);
  return mix(mix(hash.x, hash.y, t.x), mix(hash.z, hash.w, t.x), t.y);
}";

const NOISE_WGSL: &str = "
fn waffle_noise(point: vec2f) -> f32 {
  let cell = floor(point);
  let edge = fract(point);
  let t = edge * edge * (3.0 - 2.0 * edge);
  let hashes = fract(sin(vec4f(dot(cell, vec2f(127.1, 311.7))) + vec4f(0.0, 127.1, 311.7, 438.8)) * 43758.5453);
  return mix(mix(hashes.x, hashes.y, t.x), mix(hashes.z, hashes.w, t.x), t.y);
}";

fn valid_id(id: &str) -> bool {
    let Some(id) = id.strip_prefix('n') else {
        return false;
    };
    !id.starts_with('0')
        && (1..=5).contains(&id.len())
        && id.bytes().all(|byte| byte.is_ascii_digit())
}

fn scalar(value: &Value) -> Result<String> {
    let value = value
        .as_f64()
        .filter(|value| value.is_finite() && value.abs() <= 1e6)
        .ok_or("Enter a finite shader number")?;
    let mut value = value.to_string();
    if !value.contains('.') {
        value.push_str(".0");
    }
    Ok(value)
}

fn wc(ty: &str) -> &str {
    match ty {
        "float" => "f32",
        "vec2" => "vec2f",
        "vec3" => "vec3f",
        "vec4" => "vec4f",
        value => value,
    }
}

fn literal(value: &Value) -> Result<(String, String, String)> {
    let (ty, glsl, wgsl) = if value == "uv" {
        ("vec2", "uv".into(), "uv".into())
    } else if let Some(boolean) = value.as_bool() {
        ("bool", boolean.to_string(), boolean.to_string())
    } else if let Some(numbers) = value.as_array() {
        let ty = match numbers.len() {
            2 => "vec2",
            4 => "vec4",
            _ => return Err("Enter a vector or color".into()),
        };
        let numbers = numbers
            .iter()
            .map(scalar)
            .collect::<Result<Vec<_>>>()?
            .join(", ");
        (
            ty,
            format!("{ty}({numbers})"),
            format!("{}({numbers})", wc(ty)),
        )
    } else {
        let number = scalar(value)?;
        ("float", number.clone(), number)
    };
    Ok((ty.into(), glsl, wgsl))
}

fn accepted(expected: &str, actual: &str) -> bool {
    expected == actual
        || expected == "number" && actual != "bool"
        || expected == "vector" && matches!(actual, "vec2" | "vec4")
}

fn is_parameter(kind: &str) -> bool {
    matches!(kind, "parameter" | "vector_parameter" | "color_parameter")
}

fn parameter_name(name: &str) -> bool {
    name.len() <= 32
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        && !name.starts_with("gl_")
        && !name.contains("__")
        && !matches!(
            name,
            "resolution" | "room_origin" | "room_resolution" | "time" | "delta_time"
        )
}

impl<'a> GraphCompiler<'a> {
    fn visit(&mut self, id: &'a str) -> Result<()> {
        if self.expressions.contains_key(id) {
            return Ok(());
        }
        let node = self
            .nodes
            .get(id)
            .copied()
            .ok_or("Choose an existing node")?;
        let spec = &self.catalog[&node.kind];
        let label = format!("{} {}", spec.label, &id[1..]);
        if !self.active.insert(id) {
            return Err(format!("{label} creates a loop").into());
        }
        let mut args = Vec::new();
        let mut vector: Option<String> = None;
        for (index, port) in spec.ports.iter().enumerate() {
            let (ty, glsl, wgsl) =
                if let Some(link) = node.inputs.get(index).and_then(Option::as_deref) {
                    self.visit(link)?;
                    let expression = &self.expressions[link];
                    (
                        expression.ty.clone(),
                        expression.reference.clone(),
                        expression.reference.clone(),
                    )
                } else {
                    literal(&port.fallback)?
                };
            if !accepted(&port.ty, &ty) {
                return Err(format!("{label} · {} needs {}", port.name, port.ty).into());
            }
            if port.ty == "number" && ty != "float" {
                if vector.as_ref().is_some_and(|value| value != &ty) {
                    return Err(format!("{label} needs matching vector dimensions").into());
                }
                vector = Some(ty.clone());
            }
            args.push((ty, glsl, wgsl));
        }
        let ty = if spec.ty == "number" {
            vector.as_deref().unwrap_or("float")
        } else {
            &spec.ty
        };
        if ty != "float" {
            for (port, (actual, glsl, wgsl)) in spec.ports.iter().zip(&mut args) {
                if port.ty == "number" && actual == "float" {
                    *glsl = format!("{ty}({glsl})");
                    *wgsl = format!("{}({wgsl})", wc(ty));
                }
            }
        }
        let (glsl, wgsl) = if let Some(kind) = &spec.value {
            let value = if kind == "color" {
                let hex = node
                    .value
                    .as_str()
                    .and_then(|value| value.strip_prefix('#'))
                    .filter(|value| value.len() == 6)
                    .ok_or("Enter a valid color")?;
                let rgb = u32::from_str_radix(hex, 16).map_err(|_| "Enter a valid color")?;
                Value::Array(
                    [16, 8, 0]
                        .into_iter()
                        .map(|shift| Value::from(f64::from((rgb >> shift) & 255) / 255.0))
                        .chain([Value::from(1)])
                        .collect(),
                )
            } else {
                node.value.clone()
            };
            let (actual, glsl, wgsl) = literal(&value)?;
            if actual != ty || value == "uv" {
                return Err(format!("Enter a valid {}", spec.label.to_lowercase()).into());
            }
            if is_parameter(&node.kind) {
                let name = node
                    .name
                    .as_deref()
                    .filter(|name| parameter_name(name) && self.parameters.insert(name))
                    .ok_or_else(|| format!("{label} needs a unique parameter name"))?;
                (format!("params.{name}"), format!("params.{name}"))
            } else {
                (glsl, wgsl)
            }
        } else if let Some(operation) = &spec.emit {
            let mut glsl = operation.clone();
            let mut wgsl = match node.kind.as_str() {
                "screen" => "textureSample(screen_texture, screen_sampler, $0$)".to_owned(),
                "select" => "select($2$, $1$, $0$)".to_owned(),
                "modulo" => "($0$ - $1$ * floor($0$ / $1$))".to_owned(),
                _ => operation
                    .replace("vec2(", "vec2f(")
                    .replace("vec3(", "vec3f(")
                    .replace("vec4(", "vec4f("),
            };
            for (index, (_, gl_arg, wg_arg)) in args.iter().enumerate() {
                let marker = format!("${index}$");
                glsl = glsl.replace(&marker, gl_arg);
                wgsl = wgsl.replace(&marker, wg_arg);
            }
            (glsl, wgsl)
        } else {
            let source = if node.kind == "uv" {
                "uv".into()
            } else {
                format!("params.{}", node.kind)
            };
            (source.clone(), source)
        };
        self.expressions.insert(
            id,
            Expression {
                ty: ty.into(),
                reference: format!("node_{id}"),
                glsl,
                wgsl,
            },
        );
        self.order.push(id);
        self.active.remove(id);
        Ok(())
    }

    fn mark(&self, id: &'a str, used: &mut HashSet<&'a str>) {
        if used.insert(id) {
            for link in self.nodes[id].inputs.iter().filter_map(Option::as_deref) {
                self.mark(link, used);
            }
        }
    }
}

pub fn compile_graph(graph: &Value) -> Result<CompiledGraph> {
    let authored: Graph = serde_json::from_value(graph.clone())?;
    if authored.version != 1 || authored.nodes.len() > 64 {
        return Err("Use a shader graph with up to 64 nodes".into());
    }
    let catalog = CATALOG.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/shader-nodes.json")).unwrap()
    });
    let mut nodes = HashMap::new();
    for node in &authored.nodes {
        if !valid_id(&node.id)
            || catalog
                .get(&node.kind)
                .is_none_or(|spec| node.inputs.len() > spec.ports.len())
            || nodes.insert(node.id.as_str(), node).is_some()
        {
            return Err("Invalid shader node".into());
        }
    }
    let mut compiler = GraphCompiler {
        catalog,
        nodes,
        expressions: HashMap::new(),
        order: Vec::new(),
        active: HashSet::new(),
        parameters: HashSet::new(),
    };
    let output = authored
        .output
        .as_deref()
        .ok_or("Connect a color node to Fragment output")?;
    compiler.visit(output)?;
    if compiler.expressions[output].ty != "vec4" {
        return Err("Connect a color node to Fragment output".into());
    }
    for node in &authored.nodes {
        compiler.visit(&node.id)?;
    }
    let mut used = HashSet::new();
    compiler.mark(output, &mut used);
    let order: Vec<_> = compiler
        .order
        .iter()
        .copied()
        .filter(|id| used.contains(id))
        .collect();
    let kinds: HashSet<_> = order
        .iter()
        .map(|id| compiler.nodes[id].kind.as_str())
        .collect();
    let mut uniforms = Vec::new();
    for (name, ty) in [("resolution", "vec2"), ("time", "float")] {
        if kinds.contains(name) {
            uniforms.push((name, ty));
        }
    }
    for id in &order {
        let node = compiler.nodes[id];
        if is_parameter(&node.kind) {
            uniforms.push((
                node.name.as_deref().unwrap(),
                compiler.expressions[id].ty.as_str(),
            ));
        }
    }
    if uniforms
        .iter()
        .map(|(_, ty)| match *ty {
            "vec4" => 16,
            "vec2" => 8,
            _ => 4,
        })
        .sum::<usize>()
        > 224
    {
        return Err("Use fewer shader parameters".into());
    }
    let mut glsl =
        "#version 300 es\nprecision highp float;\nin vec2 uv;\nout vec4 fragment_color;\n"
            .to_owned();
    let mut wgsl = String::new();
    if kinds.contains("screen") {
        glsl.push_str("uniform sampler2D screen;\n");
        wgsl.push_str("@group(2) @binding(0) var screen_texture: texture_2d<f32>;\n@group(2) @binding(1) var screen_sampler: sampler;\n");
    }
    if !uniforms.is_empty() {
        glsl.push_str("struct Parameters {\n");
        wgsl.push_str("struct Parameters {\n");
        for (name, ty) in uniforms {
            writeln!(&mut glsl, "  {ty} {name};")?;
            // Scalar fields keep the same offsets as the desktop std140 layout.
            // Naga pads the struct's final size for uniform buffer binding.
            writeln!(&mut wgsl, "  {name}: {},", wc(ty))?;
        }
        glsl.push_str("};\nuniform Parameters params;\n");
        wgsl.push_str("}\n@group(3) @binding(0) var<uniform> params: Parameters;\n");
    }
    if kinds.contains("noise") {
        glsl.push_str(NOISE_GLSL);
        wgsl.push_str(NOISE_WGSL);
    }
    glsl.push_str("\nvoid main() {\n");
    wgsl.push_str("\n@fragment fn main(@location(1) uv: vec2f) -> @location(0) vec4f {\n");
    for id in order {
        let expression = &compiler.expressions[id];
        writeln!(
            &mut glsl,
            "  {} {} = {};",
            expression.ty, expression.reference, expression.glsl
        )?;
        writeln!(
            &mut wgsl,
            "  let {}: {} = {};",
            expression.reference,
            wc(&expression.ty),
            expression.wgsl
        )?;
    }
    writeln!(&mut glsl, "  fragment_color = node_{output};\n}}")?;
    writeln!(&mut wgsl, "  return node_{output};\n}}")?;
    let spirv = gamewaffle_shader_tools::compile_fragment(&wgsl)?;
    let mut preview = inspect(&spirv)?;
    parameter_defaults(&mut preview, graph)?;
    preview.insert("previewSource".into(), glsl.into());
    preview.insert("title".into(), "Shader preview".into());
    Ok(CompiledGraph { spirv, preview })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiles_every_studio_template_for_sdl_and_webgpu() {
        let templates: Map<String, Value> =
            serde_json::from_str(include_str!("../../data/shader-templates.json")).unwrap();
        for (name, graph) in templates {
            let shader = compile_graph(&graph).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(&shader.spirv[..4], &0x0723_0203u32.to_le_bytes());
            assert!(shader.preview["wgsl"].is_string());
            assert_eq!(shader.preview["samplesScreen"], true);
            if name == "crt" {
                let parameters = shader.preview["parameters"].as_array().unwrap();
                assert!(
                    parameters
                        .iter()
                        .any(|parameter| parameter["name"] == "speed")
                );
            }
        }
    }
}

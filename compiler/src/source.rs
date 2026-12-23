//! Read the source formats accepted by Studio, preserving workspace layout separately.

use crate::{
    project::{Error, ProjectStore},
    script::parse_script,
};
use serde_json::Value;
use std::{io, path::Path};

type Result<T> = std::result::Result<T, Error>;

pub struct Source {
    pub path: String,
    pub unit: Value,
    pub text: Option<String>,
    pub layout: Option<Value>,
}

impl Source {
    /// Keep original text for browser V3 source maps without changing the
    /// canonical editor document or its serialized layout.
    pub fn debug_unit(&self) -> Value {
        #[allow(unused_mut)]
        let mut unit = self.unit.clone();
        {
            unit["sourcePath"] = self.path.clone().into();
            if let Some(text) = &self.text { unit["source"] = text.clone().into(); }
        }
        unit
    }
}

pub fn read_script(
    store: &ProjectStore,
    preferred: &str,
    fallback: Option<&str>,
) -> Result<Option<Source>> {
    for path in std::iter::once(preferred).chain(fallback) {
        let bytes = match store.read(path) {
            Ok(bytes) => bytes,
            Err(error)
                if error
                    .downcast_ref::<io::Error>()
                    .is_some_and(|error| error.kind() == io::ErrorKind::NotFound) =>
            {
                continue;
            }
            Err(error) => return Err(error),
        };
        let metadata=if path.ends_with(".as"){
            match store.read(&metadata_path(path)){
                Ok(data)=>Some(serde_json::from_slice::<Value>(&data)?),
                Err(e) if e.downcast_ref::<io::Error>().is_some_and(|e|e.kind()==io::ErrorKind::NotFound)=>None,
                Err(e)=>return Err(e),
            }
        }else{None};
        return (if path.ends_with(".as"){decode_assembly_with_metadata(path,&bytes,metadata.as_ref())}else{decode(path,&bytes)})
            .map(Some)
            .map_err(|error| format!("{path}: {error}").into());
    }
    Ok(None)
}

/// Promote the first edited legacy variant while keeping a generated seed as fallback.
pub fn read_tile_source(
    store: &ProjectStore,
    id: &str,
    tile: &Value,
    preferred: &str,
    fallback: Option<&str>,
) -> Result<Option<Source>> {
    let shared = read_script(store, preferred, fallback)?;
    if shared.is_some() || tile["script"].is_string() {
        return Ok(shared);
    }
    let prefix = format!("scripts/tiles/{id}/");
    let files = match store.list(prefix.trim_end_matches('/')) {
        Ok(files) => files,
        Err(error)
            if error
                .downcast_ref::<io::Error>()
                .is_some_and(|error| error.kind() == io::ErrorKind::NotFound) =>
        {
            return Ok(None);
        }
        Err(error) => return Err(error),
    };
    let mut variants: Vec<_> = files
        .into_iter()
        .filter_map(|path| {
            let index = path
                .strip_prefix(&prefix)?
                .strip_suffix(".cbor")?
                .parse::<u32>()
                .ok()?;
            Some((index, path))
        })
        .collect();
    variants.sort_unstable();
    let seed = crate::format::format_script(&crate::seeds::tile(tile))?;
    let mut first = None;
    for (_, path) in variants {
        if let Some(source) = read_script(store, &path, None)? {
            if crate::format::format_script(&source.unit)? != seed {
                return Ok(Some(source));
            }
            if first.is_none() {
                first = Some(source);
            }
        }
    }
    Ok(first)
}

pub fn metadata_path(path:&str)->String{format!("{path}.meta.json")}
pub fn decode_assembly(path:&str,bytes:&[u8])->Result<Source>{decode_assembly_with_metadata(path,bytes,None)}
pub fn decode_assembly_with_metadata(path:&str,bytes:&[u8],metadata:Option<&Value>)->Result<Source>{
    let input=std::str::from_utf8(bytes)?;
    let mut layout=None;
    let mut source=String::new();
    for line in input.split_inclusive('\n'){
        let trimmed=line.trim_start_matches([' ','\t']);
        if let Some(data)=trimmed.strip_prefix("// @gw-layout "){
            if metadata.is_none(){layout=Some(serde_json::from_str(data.trim_end())?);}
        }else if !trimmed.starts_with("// @gw-cache ")&&!trimmed.starts_with("// @gw-config "){
            source.push_str(line);
        }
    }
    if let Some(metadata)=metadata{
        if metadata["version"]!=1||!metadata["config"].is_object(){return Err("Invalid AssemblyScript metadata".into());}
        layout=metadata.get("layout").cloned();
    }
    let mut unit=crate::v3::parse_source(&parse_job(path,input,metadata))?;
    unit["v3Source"]=source.into();
    unit["sourcePath"]=path.into();
    Ok(Source{path:path.into(),unit,text:None,layout})
}

fn parse_job(path:&str,input:&str,metadata:Option<&Value>)->Value{
    let module_name=path.strip_prefix("scripts/modules/").and_then(|s|s.strip_suffix(".as")).unwrap_or("");
    let parser_input:String=input.split_inclusive('\n').filter(|line|!line.trim_start().starts_with("// @gw-cache ")&&!line.trim_start().starts_with("// @gw-layout ")).collect();
    serde_json::json!({"kind":"parse","source":parser_input,"moduleName":module_name,"metadata":metadata.map(|m|&m["config"])})
}

#[cfg(not(target_arch="wasm32"))]
pub fn prefetch_assembly(store:&ProjectStore){
    if std::env::var_os("GAMEWAFFLE_V3_WEBVIEW").is_none(){return;}
    let Ok(files)=store.list("scripts") else{return;};
    let jobs=files.iter().filter(|path|path.ends_with(".as")).filter_map(|path|{
        let bytes=store.read(path).ok()?;
        let source=std::str::from_utf8(&bytes).ok()?;
        let metadata=store.read(&metadata_path(path)).ok().and_then(|bytes|serde_json::from_slice::<Value>(&bytes).ok());
        Some(parse_job(path,source,metadata.as_ref()))
    }).collect();
    // This is an optimization only. Normal file-specific diagnostics remain
    // authoritative if a source is invalid or the helper fails.
    let _=crate::v3::prefetch_sources(jobs);
}

fn decode(path: &str, bytes: &[u8]) -> Result<Source> {
    let ext = Path::new(path).extension().and_then(|ext| ext.to_str());
    if ext==Some("as"){return decode_assembly(path,bytes);}
    let (mut unit, text, layout) = if ext == Some("ws") {
        let text = std::str::from_utf8(bytes)?;
        let mut layout = None;
        let mut assembly = None;
        let mut source = String::with_capacity(text.len());
        for line in text.split_inclusive('\n') {
            if let Some(data) = line.strip_prefix("#@layout ") {
                if let Ok(value) = serde_json::from_str(data.trim_end_matches(['\r', '\n'])) {
                    layout = Some(value);
                }
            } else if let Some(data)=line.strip_prefix("#@assemblyscript ") {
                if let Ok(text)=serde_json::from_str::<String>(data.trim_end_matches(['\r','\n'])) {
                    if text.len()<=1_024_000 {assembly=Some(text);}
                }
            } else {
                source.push_str(line);
            }
        }
        let mut unit = parse_script(&source).map_err(|error| {
            let line = source
                .encode_utf16()
                .take(error.span.start)
                .filter(|&unit| unit == u16::from(b'\n'))
                .count()
                + 1;
            format!("line {line}: {error}")
        })?;
        if let Some(text)=assembly {unit["v3Source"]=text.into();}
        (unit, Some(source), layout)
    } else if ext == Some("json5") {
        let unit = json5::from_str(std::str::from_utf8(bytes)?)?;
        (unit, None, None)
    } else {
        let unit = ciborium::from_reader(bytes)?;
        (unit, None, None)
    };
    let fields = unit.as_object_mut().ok_or("Expected a script object")?;
    let text = if ext == Some("json5") {
        fields.remove("source");
        None
    } else {
        text.or_else(|| {
            fields
                .remove("source")
                .and_then(|source| source.as_str().map(str::to_owned))
        })
    };
    let layout = layout.or_else(|| fields.remove("layout"));
    Ok(Source {
        path: path.into(),
        unit,
        text,
        layout,
    })
}

/// Encode a text-based script with its optional Blockly coordinates.
pub fn text_with_layout(source: &str, layout: Option<&Value>) -> Result<String> {
    let mut output: String = source
        .split_inclusive('\n')
        .filter(|line| !line.starts_with("#@layout ") && !line.starts_with("#@assemblyscript "))
        .collect();
    if let Some(layout) =
        layout.filter(|value| value.as_object().is_some_and(|layout| !layout.is_empty()))
    {
        if !output.is_empty() && !output.ends_with('\n') {
            output.push('\n');
        }
        output.push_str("#@layout ");
        output.push_str(&serde_json::to_string(layout)?);
        output.push('\n');
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    #[test]
    fn retains_layout_and_falls_back_to_existing_scripts() {
        let workspace = tempfile::tempdir().unwrap();
        fs::write(workspace.path().join("project.json"), "{}").unwrap();
        let store = ProjectStore::open(workspace.path()).unwrap();
        let text = "on tick\nend\n";
        let layout = json!({"tick":[10,20]});
        let encoded = text_with_layout(text, Some(&layout)).unwrap();
        fs::write(workspace.path().join("room.ws"), encoded).unwrap();
        let script = read_script(&store, "new.ws", Some("room.ws"))
            .unwrap()
            .unwrap();
        assert_eq!(script.path, "room.ws");
        assert_eq!(script.text.as_deref(), Some(text));
        assert_eq!(script.layout, Some(layout));
        assert!(script.unit["events"]["tick"].is_array());
    }

    #[test]
    fn reads_json5_and_cbor_authoring_formats() {
        let source = decode("room.json5", b"{events: { tick: [], }, source: 'stale'}").unwrap();
        assert_eq!(source.unit, json!({"events":{"tick":[]}}));
        assert!(source.text.is_none());

        let input = json!({"events": {"tick":[]}, "source":"on tick\nend\n"});
        let mut data = Vec::new();
        ciborium::into_writer(&input, &mut data).unwrap();
        let source = decode("room.cbor", &data).unwrap();
        assert!(source.text.is_some());
        assert!(source.unit["events"]["tick"].is_array());
    }
}

/// Write an engine-generated metadata edit without introducing legacy script
/// storage. Existing AS executable text stays unchanged; new seeds contain
/// only initial properties and optional parameterless room-default calls.
pub fn assembly_metadata(unit:&Value,layout:Option<&Value>,is_module:bool)->Value{
    let mut config=serde_json::Map::new();
    for key in ["declarations","types","detached","collections"]{
        if key=="collections"&&is_module{continue;}
        if let Some(value)=unit.get(key){config.insert(key.into(),value.clone());}
    }
    let mut initial=serde_json::Map::new();
    if let Some(events)=unit["events"].as_object(){
        for (name,rows) in events{
            let rows:Vec<_>=rows.as_array().into_iter().flatten().filter(|row|row["op"]=="init_properties").cloned().collect();
            if !rows.is_empty(){initial.insert(name.clone(),Value::Array(rows));}
        }
    }
    if !initial.is_empty(){config.insert("initial".into(),Value::Object(initial));}
    serde_json::json!({"version":1,"config":config,"layout":layout.cloned().unwrap_or_else(||serde_json::json!({}))})
}
pub fn assembly_metadata_document(unit:&Value,_layout:Option<&Value>)->Result<String>{
    let mut source=String::new();
    if let Some(previous)=unit["v3Source"].as_str(){
        for line in previous.split_inclusive('\n'){
            let trimmed=line.trim_start_matches([' ','\t']);
            if !["// @gw-config ","// @gw-layout ","// @gw-cache "].iter().any(|marker|trimmed.starts_with(*marker)){
                source.push_str(line);
            }
        }
        if !source.ends_with('\n'){source.push('\n');}
    }else{
        if unit["routines"].as_object().is_some_and(|r|!r.is_empty()) || unit["constants"].as_object().is_some_and(|r|!r.is_empty()){
            return Err("Open and resave this script in the V3 editor before changing its metadata".into());
        }
        source.push_str("import * as gw from \"gamewaffle\";\n");
        for name in unit["imports"].as_array().into_iter().flatten(){
            let name=name.as_str().ok_or("Invalid module name")?;
            if !crate::expression::variable_name(name){return Err("Invalid module name".into());}
            source.push_str(&format!("import {{ {name} }} from \"./{name}\";\n"));
        }
        if let Some(events)=unit["events"].as_object(){
            for (name,rows) in events{
                let name=name.replace('_',"_u_").replace('.',"_d_");
                source.push_str(&format!("export function on_{name}(): void {{\n"));
                for row in rows.as_array().into_iter().flatten(){
                    if row["op"]=="init_properties"{continue;}
                    if row["op"]=="call"&&row["name"]=="room_defaults.configure"&&row["args"].as_array().is_some_and(Vec::is_empty){
                        source.push_str("  room_defaults.configure();\n");
                    }else{return Err("Open and resave this script in the V3 editor before changing its metadata".into());}
                }
                source.push_str("}\n");
            }
        }
    }
    Ok(source)
}

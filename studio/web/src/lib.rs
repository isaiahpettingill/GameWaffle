//! Browser transport for the native Studio editor API.

use gamewaffle_compiler::project::{Changes, ProjectStore};
use gamewaffle_studio_core::{Method, editor::Editor};
use js_sys::{Array, Uint8Array};
use std::collections::{BTreeMap, HashMap};
use wasm_bindgen::prelude::*;

fn error(message: impl std::fmt::Display) -> JsValue {
    js_sys::Error::new(&message.to_string()).into()
}

#[wasm_bindgen]
pub struct BrowserProject(Editor);

#[wasm_bindgen]
impl BrowserProject {
    #[wasm_bindgen(constructor)]
    pub fn new(files: Array, label: &str, seed: &[u8], revision: u32) -> Result<Self, JsValue> {
        let files = files
            .iter()
            .map(|entry| {
                let entry = entry
                    .dyn_into::<Array>()
                    .map_err(|_| error("Expected a project file"))?;
                let name = entry
                    .get(0)
                    .as_string()
                    .ok_or_else(|| error("Expected a file name"))?;
                let data = entry
                    .get(1)
                    .dyn_into::<Uint8Array>()
                    .map_err(|_| error("Expected file bytes"))?;
                Ok((name, data.to_vec()))
            })
            .collect::<Result<BTreeMap<String, Vec<u8>>, JsValue>>()?;
        Self::open(
            ProjectStore::from_memory(files).map_err(error)?,
            label,
            seed,
            revision,
        )
    }

    pub fn request(
        &mut self,
        method: &str,
        path: &str,
        parameters: &str,
        body: &[u8],
    ) -> Result<Array, JsValue> {
        let method = Method::from_bytes(method.as_bytes()).map_err(error)?;
        let parameters: HashMap<String, String> =
            serde_json::from_str(parameters).map_err(error)?;
        let response = self.0.request(&method, path, &parameters, body);
        let result = Array::new();
        result.push(&response.status.into());
        result.push(&response.mime.into());
        result.push(&Uint8Array::from(response.bytes.as_ref()));
        Ok(result)
    }

    pub fn take_changes(&mut self) -> Array {
        let changes: Changes = self.0.take_changes();
        changes
            .into_iter()
            .map(|(name, data)| file(&name, data.as_deref()))
            .collect()
    }

    pub fn revision(&self) -> u32 {
        self.0.revision() as u32
    }
}

impl BrowserProject {
    fn open(store: ProjectStore, label: &str, seed: &[u8], revision: u32) -> Result<Self, JsValue> {
        let seed = seed
            .try_into()
            .map_err(|_| error("Expected a 32-byte signing seed"))?;
        Ok(Self(
            Editor::open_memory(store, label, seed, u64::from(revision)).map_err(error)?,
        ))
    }
}

#[wasm_bindgen]
pub fn read_project_archive(bytes: &[u8]) -> Result<Array, JsValue> {
    let store = ProjectStore::from_archive_bytes(bytes).map_err(error)?;
    store
        .list("")
        .map_err(error)?
        .into_iter()
        .map(|name| Ok(file(&name, Some(&store.read(&name).map_err(error)?))))
        .collect()
}

#[wasm_bindgen]
pub fn web_aot(cartridge: &[u8]) -> Result<Vec<u8>, JsValue> {
    gamewaffle_runtime::compile_aot_scripts(cartridge).map_err(error)
}

fn file(name: &str, data: Option<&[u8]>) -> Array {
    let entry = Array::new();
    entry.push(&name.into());
    entry.push(&data.map_or(JsValue::NULL, |data| Uint8Array::from(data).into()));
    entry
}

#[wasm_bindgen]
pub fn v3_pending() -> String { gamewaffle_compiler::v3::pending() }
#[wasm_bindgen]
pub fn v3_provide(key: &str, bytes: &[u8]) -> Result<(),JsValue> {
    gamewaffle_compiler::v3::provide(key,bytes).map_err(error)
}
#[wasm_bindgen]
pub fn v3_clear() { gamewaffle_compiler::v3::clear() }

#[wasm_bindgen]
pub fn v3_set_parser(parser:js_sys::Function){
    gamewaffle_compiler::v3::set_parser(Box::new(move |job|{
        let result=parser.call1(&JsValue::NULL,&JsValue::from_str(job))
            .map_err(|e|format!("AssemblyScript parse failed: {e:?}"))?;
        Ok(result.as_string().ok_or("Expected parsed AssemblyScript JSON")?)
    }));
}

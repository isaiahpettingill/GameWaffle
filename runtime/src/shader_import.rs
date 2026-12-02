use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn inspect_spirv(data: &[u8]) -> Result<String, String> {
    gamewaffle_shader_tools::inspect_spirv(data)
}

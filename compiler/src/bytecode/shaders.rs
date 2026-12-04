use super::*;

impl Emitter<'_> {
    pub(super) fn shader_pipeline(
        &mut self,
        row: &Value,
        background: bool,
        depth: u8,
    ) -> Result<()> {
        if self
            .scope
            .is_some_and(|scope| !matches!(scope, Scope::Game | Scope::Room))
        {
            return Err("Apply shaders in a Room or Game script".into());
        }
        if background && self.scope == Some(Scope::Game) {
            return Err("Apply background shaders in a Room script".into());
        }
        let passes = row["passes"]
            .as_array()
            .filter(|passes| passes.len() <= 8)
            .ok_or("Use up to eight passes in a shader pipeline")?;
        self.bytes(&[135]);
        let empty = Object::new();
        for pass in passes {
            let name = pass["shader"].as_str().unwrap_or_default();
            if self
                .unavailable_shaders
                .is_some_and(|shaders| shaders.contains_key(name))
            {
                continue;
            }
            let shader = self
                .shaders
                .and_then(|shaders| shaders.get(name))
                .ok_or_else(|| format!("Choose a shader asset: {name}"))?;
            self.usage.shader_assets.insert(name.to_owned());
            let uniform_words = shader
                .descriptor
                .get("uniformSize")
                .and_then(Value::as_u64)
                .filter(|size| *size <= 256 && *size % 4 == 0)
                .unwrap_or(0)
                / 4;
            let name = self.named(name);
            self.bytes(&[136]);
            self.word(name);
            self.bytes(&[uniform_words as u8]);
            let params = shader.descriptor["parameters"]
                .as_array()
                .ok_or("Invalid shader parameters")?;
            let provided = pass["parameters"].as_object().unwrap_or(&empty);
            for name in provided.keys() {
                if !params.iter().any(|param| {
                    param["name"] == name.as_str()
                        && param["automatic"].is_null()
                        && param["hidden"] != true
                }) {
                    return Err(format!("Unknown shader parameter {name}"));
                }
            }
            for param in params.iter().filter(|param| param["automatic"].is_null()) {
                let name = param["name"].as_str().unwrap_or_default();
                let Some(values) = provided.get(name).or_else(|| param.get("defaults")) else {
                    continue;
                };
                let values = values
                    .as_array()
                    .filter(|values| Some(values.len() as u64) == param["lanes"].as_u64())
                    .ok_or_else(|| format!("Invalid shader parameter {name}"))?;
                let kind = match param["kind"].as_str() {
                    Some("float") => 0,
                    Some("int") => 1,
                    Some("uint") => 2,
                    _ => return Err(format!("Invalid shader parameter {name}")),
                };
                let word = param["offset"]
                    .as_u64()
                    .ok_or("Invalid shader parameter offset")?
                    / 4;
                for (index, value) in values.iter().enumerate() {
                    let ty = self.expression(value, 0, depth + 1)?;
                    if (kind == 0 && !ty.numeric()) || (kind != 0 && ty != Type::Integer) {
                        let scalar = if kind == 0 { "a number" } else { "an integer" };
                        return Err(format!("Shader parameter {name} requires {scalar}"));
                    }
                    self.bytes(&[137, 0, 0, (word + index as u64) as u8, kind]);
                }
            }
        }
        self.bytes(&[
            138,
            if background {
                2
            } else if self.scope == Some(Scope::Game) {
                1
            } else {
                0
            },
        ]);
        Ok(())
    }
}

//! Resolve script imports through the same project store used by the editor.

use crate::{
    expression::variable_name,
    project::{Error, ProjectStore},
    script::parse_script,
};
use serde_json::{Map, Value};
use std::collections::HashSet;

type Result<T> = std::result::Result<T, Error>;

pub fn load_modules(unit: &Value, store: &ProjectStore) -> Result<Map<String, Value>> {
    load_modules_for(unit, store, None)
}

pub fn load_modules_for(
    unit: &Value,
    store: &ProjectStore,
    root: Option<&str>,
) -> Result<Map<String, Value>> {
    let mut modules = Map::new();
    let mut visiting = root.into_iter().map(str::to_owned).collect();
    load(unit, store, &mut modules, &mut visiting, 0)?;
    Ok(modules)
}

fn load(
    unit: &Value,
    store: &ProjectStore,
    modules: &mut Map<String, Value>,
    visiting: &mut HashSet<String>,
    depth: usize,
) -> Result<()> {
    let Some(imports) = unit["imports"].as_array() else {
        return Ok(());
    };
    for name in imports {
        let name = name
            .as_str()
            .filter(|name| variable_name(name))
            .ok_or_else(|| format!("Invalid or circular import {name}"))?;
        if depth >= 128 || visiting.contains(name) {
            return Err(format!("Invalid or circular import {name}").into());
        }
        if modules.contains_key(name) {
            continue;
        }
        let path = format!("scripts/modules/{name}.ws");
        let source = store
            .read(&path)
            .map_err(|error| format!("Cannot read {path}: {error}"))?;
        let text = std::str::from_utf8(&source).map_err(|error| format!("{path}: {error}"))?;
        #[allow(unused_mut)]
        let mut unit = parse_script(text).map_err(|error| format!("{path}: {error}"))?;
        if unit["events"]
            .as_object()
            .is_some_and(|events| !events.is_empty())
        {
            return Err(format!("Move event handlers out of {path}").into());
        }
        if unit["declarations"]["resources"]
            .as_object()
            .is_some_and(|entries| !entries.is_empty())
        {
            return Err(format!("Declare text resources in the Game script: {path}").into());
        }
        visiting.insert(name.into());
        load(&unit, store, modules, visiting, depth + 1)?;
        visiting.remove(name);
        #[cfg(target_arch="wasm32")]
        {
            unit["source"] = text.into();
            unit["sourcePath"] = path.into();
        }
        modules.insert(name.into(), unit);
    }
    Ok(())
}

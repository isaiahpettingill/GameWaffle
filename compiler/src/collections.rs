//! Validate the object ownership graph and resolve inventory field types.

use crate::expression::variable_name;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};

type Object = Map<String, Value>;
type Result<T> = std::result::Result<T, String>;

pub fn scalar(kind: &str) -> bool {
    matches!(kind, "integer" | "real" | "boolean" | "string")
}

pub fn literal_type(value: &Value) -> Option<&'static str> {
    match value {
        Value::Number(number)
            if number
                .as_i64()
                .is_some_and(|n| n.unsigned_abs() <= 9_007_199_254_740_991) =>
        {
            Some("integer")
        }
        Value::Object(fields)
            if fields.len() == 1 && fields.get("real").is_some_and(Value::is_number) =>
        {
            Some("real")
        }
        Value::Bool(_) => Some("boolean"),
        Value::String(text) if text.len() <= 4096 => Some("string"),
        _ => None,
    }
}

#[derive(Default)]
pub struct Schema {
    pub types: Object,
    pub inventories: Object,
    pub arrays: Object,
    pub game: Option<String>,
    pub players: Option<String>,
}

impl Schema {
    pub fn validate(input: &Value) -> Result<Self> {
        let group = |name: &str| -> Result<Object> {
            let Some(value) = input.get(name).filter(|value| !value.is_null()) else {
                return Ok(Map::new());
            };
            value
                .as_object()
                .filter(|entries| entries.len() <= 64 && entries.keys().all(|id| variable_name(id)))
                .cloned()
                .ok_or("Use up to 64 named object types, inventories, and arrays".into())
        };
        let types = group("types")?;
        let inventories = group("inventories")?;
        let arrays = group("arrays")?;
        let mut heights = HashMap::new();
        for id in types.keys() {
            height(id, &types, &mut heights, &mut Vec::new())?;
        }
        for (id, allowed) in &inventories {
            let valid = allowed.as_array().is_some_and(|items| {
                let mut seen = HashSet::new();
                !items.is_empty()
                    && items.iter().all(|item| {
                        item.as_str()
                            .is_some_and(|item| types.contains_key(item) && seen.insert(item))
                    })
            });
            if !valid || matches!(id.as_str(), "game" | "players") {
                return Err(format!("Declare valid object types for inventory {id}"));
            }
        }
        for (id, kind) in &arrays {
            if !matches!(kind.as_str(), Some("integer" | "real")) {
                return Err(format!("Array {id} must contain integers or reals"));
            }
        }
        let root = |name: &str| -> Result<Option<String>> {
            match input.get(name).filter(|value| !value.is_null()) {
                Some(value) => value
                    .as_str()
                    .filter(|key| types.contains_key(*key))
                    .map(|key| Some(key.to_owned()))
                    .ok_or_else(|| format!("Declare an object type for {name}")),
                None => Ok(None),
            }
        };
        let game = root("game")?;
        let players = root("players")?;
        Ok(Self {
            types,
            inventories,
            arrays,
            game,
            players,
        })
    }

    pub fn inventory_types(&self, id: &str) -> Option<Vec<&str>> {
        match id {
            "game" => self.game.as_deref().map(|name| vec![name]),
            "players" => self.players.as_deref().map(|name| vec![name]),
            name => self
                .inventories
                .get(name)?
                .as_array()
                .map(|types| types.iter().filter_map(Value::as_str).collect()),
        }
    }

    pub fn property_type(&self, inventory: &str, path: &str) -> Result<&str> {
        let names: Vec<_> = path.split('.').collect();
        if names.len() > 16 || names.iter().any(|name| !variable_name(name)) {
            return Err("Choose a property path".into());
        }
        let mut found = HashSet::new();
        for object in self.inventory_types(inventory).unwrap_or_default() {
            let mut ty = Some(object);
            for name in &names {
                ty = ty.and_then(|ty| self.types[ty][*name]["type"].as_str());
            }
            if let Some(ty) = ty {
                found.insert(ty);
            }
        }
        if found.len() != 1 {
            return Err(format!(
                "Choose a property with one type in {inventory}: {path}"
            ));
        }
        Ok(found.into_iter().next().unwrap())
    }

    /// Convert literal defaults to the string representation consumed by the runtime.
    pub fn runtime(&self) -> Value {
        let types: Object = self
            .types
            .iter()
            .map(|(id, fields)| {
                let properties: Object = fields
                    .as_object()
                    .unwrap()
                    .iter()
                    .map(|(name, field)| {
                        let kind = field["type"].as_str().unwrap();
                        let mut output = json!({"type":kind});
                        if let Some(value) = field.get("default") {
                            output["default"] = literal_string(value).into();
                        }
                        (name.clone(), output)
                    })
                    .collect();
                (id.clone(), Value::Object(properties))
            })
            .collect();
        let mut schema = json!({"types":types,"inventories":self.inventories,"arrays":self.arrays});
        if let Some(game) = &self.game {
            schema["game"] = game.clone().into();
        }
        if let Some(players) = &self.players {
            schema["players"] = players.clone().into();
        }
        schema
    }
}

pub fn literal_string(value: &Value) -> String {
    if let Some(text) = value.as_str() {
        return text.to_owned();
    }
    if let Some(real) = value["real"].as_f64() {
        return real.to_string();
    }
    value.to_string()
}

fn height<'a>(
    id: &'a str,
    types: &'a Object,
    heights: &mut HashMap<&'a str, usize>,
    active: &mut Vec<&'a str>,
) -> Result<usize> {
    if let Some(height) = heights.get(id) {
        return Ok(*height);
    }
    if active.contains(&id) {
        active.push(id);
        return Err(format!(
            "Circular object types are forbidden: {}",
            active.join(" → ")
        ));
    }
    let fields = types
        .get(id)
        .and_then(Value::as_object)
        .filter(|fields| fields.len() <= 32)
        .ok_or_else(|| format!("Unknown or invalid object type {id}"))?;
    active.push(id);
    let mut depth = 1;
    for (name, field) in fields {
        let kind = field["type"]
            .as_str()
            .filter(|_| variable_name(name))
            .ok_or_else(|| format!("Invalid property on {id}"))?;
        if scalar(kind) {
            if let Some(value) = field.get("default") {
                let actual = literal_type(value);
                if actual != Some(kind) && !(kind == "real" && actual == Some("integer")) {
                    return Err(format!("Default for {id}.{name} must be {kind}"));
                }
            }
        } else {
            if field.get("default").is_some() {
                return Err("Object properties are created through their inventory paths".into());
            }
            depth = depth.max(1 + height(kind, types, heights, active)?);
        }
    }
    if depth > 16 {
        return Err("Object types can be nested up to 16 levels".into());
    }
    active.pop();
    heights.insert(id, depth);
    Ok(depth)
}

pub struct Alias {
    pub name: String,
    pub kind: &'static str,
    pub scope: Option<&'static str>,
}

pub type Aliases = HashMap<String, HashMap<String, Alias>>;

pub fn aliases(globals: &Object, flags: &Object, items: &Object) -> Aliases {
    let mut game = HashMap::new();
    for (name, value) in globals {
        if let Some(kind) = literal_type(value) {
            let scope = match kind {
                "integer" => "global",
                "real" => "global_real",
                "boolean" => "global_bool",
                _ => "global_string",
            };
            game.insert(
                format!("globals.{name}"),
                Alias {
                    name: name.clone(),
                    kind,
                    scope: Some(scope),
                },
            );
        }
    }
    for name in flags.keys() {
        game.insert(
            format!("flags.{name}"),
            Alias {
                name: name.clone(),
                kind: "boolean",
                scope: Some("flag"),
            },
        );
    }
    let players = items
        .keys()
        .map(|name| {
            (
                format!("items.{name}"),
                Alias {
                    name: name.clone(),
                    kind: "integer",
                    scope: None,
                },
            )
        })
        .collect();
    HashMap::from([("game".into(), game), ("players".into(), players)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_owned_children_and_rejects_cycles() {
        let input = json!({
            "types": {"Item":{"price":{"type":"integer","default":4}}, "Slot":{"item":{"type":"Item"}}},
            "inventories": {"backpack":["Slot"]}
        });
        let schema = Schema::validate(&input).unwrap();
        assert_eq!(
            schema.property_type("backpack", "item.price").unwrap(),
            "integer"
        );
        assert_eq!(schema.runtime()["types"]["Item"]["price"]["default"], "4");
        assert!(Schema::validate(&json!({"types":{"Item":{"parent":{"type":"Item"}}}})).is_err());
    }
}

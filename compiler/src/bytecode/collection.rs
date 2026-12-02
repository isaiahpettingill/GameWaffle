use super::*;

pub(super) const QUERIES: &[&str] = &[
    "inventory.length",
    "inventory.type",
    "inventory.has",
    "inventory.get",
    "array.length",
    "array.at",
];

impl Emitter<'_> {
    pub(super) fn collection_query(
        &mut self,
        name: &str,
        code: usize,
        args: &[Value],
        target: u8,
        depth: u8,
    ) -> Result<Type> {
        let id = args.first().and_then(Value::as_str).unwrap_or_default();
        let path = if matches!(code, 2 | 3) {
            args.get(2).and_then(Value::as_str)
        } else {
            None
        };
        let inventory = code < 4;
        let count = [1, 2, 3, 3, 1, 2][code];
        let alias = path.and_then(|path| self.aliases.get(id)?.get(path));
        let declared = if inventory {
            alias.is_some()
                || (code < 2 && matches!(id, "game" | "players"))
                || self.schema.inventory_types(id).is_some()
        } else {
            self.schema.arrays.contains_key(id)
        };
        if args.len() != count || !declared {
            return Err(format!(
                "{name} requires a declared collection and {count} arguments"
            ));
        }
        if let Some(alias) = alias
            && let Some(scope) = alias.scope
        {
            if args[1].as_i64() != Some(1) {
                return Err("Use slot 1 for a Game property".into());
            }
            if code == 2 {
                return self.expression(&Value::Bool(true), target, depth + 1);
            }
            let (scope, ty, prefix) = scopes(scope)?;
            let name = self.named(&format!("{prefix}{}", alias.name));
            self.load(target, scope, name);
            return Ok(ty);
        }
        let property = if matches!(code, 2 | 3) {
            Some(if let Some(alias) = alias {
                alias.kind
            } else {
                self.schema.property_type(id, path.unwrap_or_default())?
            })
        } else {
            None
        };
        let kind = match code {
            0 | 4 => "integer",
            1 => "string",
            2 => "boolean",
            3 => property.unwrap_or_default(),
            _ => self.schema.arrays[id].as_str().unwrap_or_default(),
        };
        let ty =
            Type::parse(kind).map_err(|_| "Read a scalar property through its inventory path")?;
        if count > 1 {
            let ty = self.expression(&args[1], target, depth + 1)?;
            self.coerce(ty, Type::Integer, "Collection index", target)?;
        }
        let id = self.named(id);
        let path = self.named(path.unwrap_or_default());
        self.bytes(&[126, target, code as u8]);
        self.word(id);
        self.word(u16::from(target));
        self.word(path);
        Ok(ty)
    }

    pub(super) fn collection_command(&self, row: &Value, op: &str) -> Result<Option<Type>> {
        if op.starts_with("array_") {
            let id = text(row, "array").unwrap_or_default();
            let kind = self.schema.arrays[id]
                .as_str()
                .ok_or_else(|| format!("Declare number array {id} in the Game script"))?;
            return Type::parse(kind).map(Some);
        }
        if !op.starts_with("inventory_") {
            return Ok(None);
        }
        let id = text(row, "inventory").unwrap_or_default();
        let path = text(row, "property");
        let alias = if op == "inventory_set" {
            path.and_then(|path| self.aliases.get(id)?.get(path))
        } else {
            None
        };
        let allowed = self
            .schema
            .inventory_types(id)
            .or_else(|| alias.map(|_| Vec::new()))
            .ok_or_else(|| format!("Declare inventory {id} in the Game script"))?;
        if matches!(op, "inventory_append" | "inventory_remove") && matches!(id, "game" | "players")
        {
            return Err("Game and player property objects have fixed ownership".into());
        }
        if op == "inventory_append"
            && !text(row, "object_type").is_some_and(|ty| allowed.contains(&ty))
        {
            return Err("Choose an allowed object type".into());
        }
        if let Some(path) = path {
            let kind = if let Some(alias) = alias {
                alias.kind
            } else {
                self.schema.property_type(id, path)?
            };
            if (op == "inventory_set") != collections::scalar(kind) {
                return Err(
                    "Use scalar assignment or child object creation for this property type".into(),
                );
            }
            if collections::scalar(kind) {
                return Type::parse(kind).map(Some);
            }
        }
        Ok(None)
    }

    pub(super) fn store_game_property(&mut self, row: &Value, depth: u8) -> Result<()> {
        if row["index"].as_i64() != Some(1) {
            return Err("Use slot 1 for a Game property".into());
        }
        let path = row["property"].as_str().expect("checked alias");
        let alias = &self.aliases["game"][path];
        let (scope, ty, prefix) = scopes(alias.scope.expect("game alias has scope"))?;
        let actual = self.expression(&row["value"], 0, depth + 1)?;
        self.coerce(actual, ty, path, 0)?;
        let name = self.named(&format!("{prefix}{}", alias.name));
        self.bytes(&[STORE, scope]);
        self.word(name);
        self.bytes(&[0]);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::parse_script;

    #[test]
    fn emits_typed_inventory_array_and_game_property_access() {
        let script = parse_script(concat!(
            "global score = 3\n",
            "flag alive = true\n",
            "object Gear\n price: integer = 4\nend\n",
            "inventory pack: Gear\narray values: real\n",
            "on tick\n",
            " inventory_append(\"pack\", \"Gear\")\n",
            " inventory_set(\"pack\", 1, \"price\", 6)\n",
            " array_append(\"values\", inventory.get(\"pack\", 1, \"price\"))\n",
            " inventory_set(\"game\", 1, \"globals.score\", 12)\n",
            " global_real.total = array.at(\"values\", 1)\n",
            " flag.alive = inventory.has(\"game\", 1, \"flags.alive\")\n",
            "end\n",
        ))
        .unwrap();
        let program = compile_events(&script, false)
            .unwrap()
            .remove("tick")
            .unwrap();
        assert_eq!(
            program.code,
            [
                118, 0, 0, 1, 0, 10, 1, 0, 0, 10, 3, 1, 0, 120, 0, 0, 1, 0, 2, 0, 3, 0, 10, 1, 0,
                0, 126, 1, 3, 0, 0, 1, 0, 2, 0, 13, 1, 17, 1, 1, 123, 3, 0, 1, 0, 10, 0, 2, 0, 12,
                1, 4, 0, 0, 10, 0, 0, 0, 126, 0, 5, 3, 0, 0, 0, 5, 0, 12, 10, 6, 0, 0, 10, 0, 0, 0,
                12, 2, 7, 0, 0
            ]
        );
        assert_eq!(
            program.names,
            [
                "pack",
                "Gear",
                "price",
                "values",
                "score",
                "",
                "real.total",
                "alive"
            ]
        );
        assert_eq!(program.integers, [1, 6, 12]);
    }
}

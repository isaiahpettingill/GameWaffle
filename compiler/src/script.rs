//! WaffleScript declarations and statements, in the authoring AST shared by the editor.

use crate::{
    bytecode::command_fields,
    expression::{Diagnostic, Parser, Result, object, variable_name},
    lexer::Kind,
};
use serde_json::{Map, Value, json};
use std::collections::HashSet;

type Fields = Map<String, Value>;

const EVENTS: &[&str] = &[
    "init",
    "start",
    "clone_start",
    "game_startup",
    "use_item",
    "restored",
    "tick",
    "a",
    "b",
    "x",
    "menu",
    "begin_contact",
    "end_contact",
    "damage",
    "destroy",
    "fall",
    "animation_finished",
    "menu_selected",
];

pub fn parse_script(source: &str) -> Result<Value> {
    let mut script = Script::new(source).parse()?;
    let detached: Vec<_> = source
        .lines()
        .filter_map(|line| line.strip_prefix("#@detached "))
        .filter_map(|text| serde_json::from_str::<Value>(text).ok())
        .filter(|block| block["type"].is_string())
        .collect();
    if !detached.is_empty() {
        script["detached"] = Value::Array(detached);
    }
    Ok(script)
}

pub fn parse_script_with_locations(source: &str, file: &str) -> Result<Value> {
    let mut parser = Script::new(source);
    let mut offset = 0;
    let mut lines = vec![0];
    for line in source.split_inclusive('\n') {
        offset += line.encode_utf16().count();
        lines.push(offset);
    }
    parser.line_offsets = Some(lines);
    let mut unit = parser.parse()?;
    unit["_debug_file"] = file.into();
    Ok(unit)
}

struct Script<'a> {
    input: Parser<'a>,
    procedures: HashSet<String>,
    line_offsets: Option<Vec<usize>>,
}

impl<'a> Script<'a> {
    fn new(source: &'a str) -> Self {
        let input = Parser::new(source);
        let mut procedures = HashSet::new();
        for (index, window) in input.tokens.windows(3).enumerate() {
            if window[0].text == "proc"
                && window[2].text == "("
                && (index == 0 || input.tokens[index - 1].kind == Kind::Newline)
            {
                let mut name = Parser::new(window[1].text);
                if let Ok(name) = name.name(true) {
                    procedures.insert(name);
                }
            }
        }
        Self {
            input,
            procedures,
            line_offsets: None,
        }
    }

    fn parse(mut self) -> Result<Value> {
        let mut events = Fields::new();
        let mut routines = Fields::new();
        let mut imports = Vec::new();
        let mut constants = Fields::new();
        let mut types = Fields::new();
        let mut game = json!({"globals":{}, "flags":{}, "events":{}, "controls":{}, "menus":{}, "resources":{}});
        let mut collections = json!({"types":{}, "inventories":{}, "arrays":{}});
        self.newlines();
        while self.input.peek().is_some() {
            let keyword = self.input.peek().unwrap().text;
            let start = self.input.peek().unwrap().span.start;
            self.input.cursor += 1;
            match keyword {
                "use" => imports.push(self.input.name(false)?),
                "enum" | "bitflags" => self.type_declaration(keyword, &mut types)?,
                "object" => self.object_type(&mut collections)?,
                "game_properties" | "player_properties" => {
                    let root = if keyword == "game_properties" {
                        "game"
                    } else {
                        "players"
                    };
                    if collections.get(root).is_some() {
                        return Err(self.input.error("Properties already have an object type"));
                    }
                    self.input.need(":")?;
                    collections[root] = self.input.name(false)?.into();
                }
                "inventory" | "array" => self.collection(keyword, &mut collections)?,
                "input" | "menu" | "menu_screen" => self.controls(keyword, &mut game)?,
                "resource" | "global" | "flag" | "event" => {
                    self.game_declaration(keyword, &mut game)?
                }
                "const" => {
                    let name = self.input.name(true)?;
                    self.input.need("=")?;
                    let value = self.value()?;
                    if constants.contains_key(&name) || !constant(&value) {
                        return Err(self
                            .input
                            .error("Give each constant a unique name and a literal value"));
                    }
                    constants.insert(name, value);
                }
                "on" => {
                    let name = self.event()?;
                    if !valid_event(&name) || events.contains_key(&name) {
                        let last = &self.input.tokens[self.input.cursor - 1];
                        return Err(Diagnostic {
                            message: format!("Unknown or duplicate event {name}"),
                            span: start..last.span.start + name.encode_utf16().count(),
                        });
                    }
                    self.line()?;
                    let body = self.body(0)?;
                    self.input.need("end")?;
                    events.insert(name, body);
                }
                "proc" | "def" => self.routine(keyword, &mut routines)?,
                _ => {
                    self.input.cursor -= 1;
                    return Err(self
                        .input
                        .error("Expected a declaration, routine, or event handler"));
                }
            }
            self.line()?;
        }
        if !imports.iter().any(|name| name == "entity") {
            for value in events
                .values_mut()
                .chain(routines.values_mut())
                .chain(constants.values_mut())
            {
                migrate_entity_queries(value);
            }
            migrate_entity_queries(&mut game);
            migrate_entity_queries(&mut collections);
        }
        let mut unit = Fields::from_iter([
            ("events".into(), Value::Object(events)),
            ("routines".into(), Value::Object(routines)),
            ("imports".into(), json!(imports)),
        ]);
        for (key, fields) in [("constants", constants), ("types", types)] {
            if !fields.is_empty() {
                unit.insert(key.into(), Value::Object(fields));
            }
        }
        for (key, data) in [("declarations", game), ("collections", collections)] {
            if data
                .as_object()
                .unwrap()
                .values()
                .any(|value| !value.as_object().is_some_and(Fields::is_empty))
            {
                unit.insert(key.into(), data);
            }
        }
        Ok(Value::Object(unit))
    }

    fn type_declaration(&mut self, kind: &str, types: &mut Fields) -> Result<()> {
        let name = self.input.name(false)?;
        if types.contains_key(&name) {
            return Err(self.input.error("Use a unique type name"));
        }
        self.input.need("{")?;
        self.newlines();
        let mut members = Fields::new();
        while !self.input.eat("}") {
            let member = self.input.name(false)?;
            if members.contains_key(&member) {
                return Err(self.input.error("Use a unique member name"));
            }
            let fields = if kind == "enum" && self.input.eat("(") {
                let fields = self.names()?;
                self.input.need(")")?;
                fields
            } else {
                Vec::new()
            };
            members.insert(member, json!(fields));
            if !self.input.eat(",") && self.input.text() != "}" {
                return Err(self.input.error("Separate members with a comma"));
            }
            self.newlines();
        }
        types.insert(
            name,
            object([("kind", kind.into()), ("members", Value::Object(members))]),
        );
        Ok(())
    }

    fn object_type(&mut self, collections: &mut Value) -> Result<()> {
        let name = self.input.name(false)?;
        let types = collections["types"].as_object_mut().unwrap();
        if types.contains_key(&name) {
            return Err(self.input.error("Object type already exists"));
        }
        self.line()?;
        let mut fields = Fields::new();
        while !self.input.eat("end") {
            let field = self.input.name(false)?;
            if fields.contains_key(&field) {
                return Err(self.input.error("Duplicate object property"));
            }
            self.input.need(":")?;
            let mut value = Fields::from_iter([("type".into(), self.input.name(false)?.into())]);
            if self.input.eat("=") {
                value.insert("default".into(), self.value()?);
            }
            fields.insert(field, Value::Object(value));
            self.line()?;
        }
        types.insert(name, Value::Object(fields));
        Ok(())
    }

    fn collection(&mut self, kind: &str, collections: &mut Value) -> Result<()> {
        let name = self.input.name(false)?;
        let group = if kind == "inventory" {
            "inventories"
        } else {
            "arrays"
        };
        if collections[group].get(&name).is_some() {
            return Err(self.input.error("Collection name already exists"));
        }
        self.input.need(":")?;
        collections[group][name] = if kind == "inventory" {
            json!(self.names()?)
        } else {
            self.input.name(false)?.into()
        };
        Ok(())
    }

    fn controls(&mut self, kind: &str, game: &mut Value) -> Result<()> {
        let name = self.input.name(false)?;
        let group = if kind == "input" { "controls" } else { "menus" };
        if game[group].get(&name).is_some() {
            return Err(self.input.error(format!("Use a unique {kind} name")));
        }
        self.input.need("=")?;
        game[group][name] = if kind == "input" {
            json!(self.names()?)
        } else {
            let mut entries = self.values()?;
            if entries.len() < 2 || !entries.iter().all(Value::is_string) {
                return Err(self
                    .input
                    .error("Give the menu a title and one or more text options"));
            }
            let mut menu = object([
                ("title", entries.remove(0)),
                ("options", Value::Array(entries)),
            ]);
            if kind == "menu_screen" {
                menu["fullScreen"] = true.into();
            }
            menu
        };
        Ok(())
    }

    fn game_declaration(&mut self, kind: &str, game: &mut Value) -> Result<()> {
        let name = self.input.name(matches!(kind, "global" | "flag"))?;
        let group = match kind {
            "global" => "globals",
            "flag" => "flags",
            "event" => "events",
            _ => "resources",
        };
        let value = if kind == "event" && self.input.text() != "=" {
            name.replace('_', " ").into()
        } else {
            self.input.need("=")?;
            self.value()?
        };
        let valid = match kind {
            "resource" => value.as_str().is_some_and(|text| text.len() <= 4096),
            "flag" => value.is_boolean(),
            "event" => value
                .as_str()
                .is_some_and(|text| !text.trim().is_empty() && text.encode_utf16().count() <= 100),
            _ => constant(&value),
        };
        if !valid || game[group].get(&name).is_some() {
            return Err(self.input.error(if kind == "resource" {
                "Give each resource a unique name and a quoted string of up to 4096 bytes".into()
            } else {
                format!("Use a unique name and a valid {kind} value")
            }));
        }
        game[group][name] = value;
        Ok(())
    }

    fn routine(&mut self, kind: &str, routines: &mut Fields) -> Result<()> {
        let at = self.input.cursor;
        let name = self.input.name(true)?;
        if name == "item_key" {
            self.input.cursor = at;
            return Err(self.input.error("item_key is reserved for item references"));
        }
        let mut params = Vec::new();
        let mut param_types = Vec::new();
        self.input.need("(")?;
        if !self.input.eat(")") {
            loop {
                let parameter = self.input.name(true)?;
                let param_type = if self.input.eat(":") {
                    self.input.name(false)?
                } else {
                    "integer".into()
                };
                params.push(parameter);
                param_types.push(param_type);
                if !self.input.eat(",") {
                    break;
                }
            }
            self.input.need(")")?;
        }
        if params.len() > 8 {
            return Err(self.input.error("Use up to 8 parameters"));
        }
        for (parameter, kind) in params.iter().zip(&param_types) {
            if !matches!(kind.as_str(), "integer" | "real" | "boolean" | "string") {
                return Err(self.input.error(format!(
                    "Parameter {} must be integer, real, boolean, or string",
                    json!(parameter)
                )));
            }
        }
        if params.iter().collect::<HashSet<_>>().len() != params.len() {
            return Err(self.input.error("Use a different name for each parameter"));
        }
        if routines.contains_key(&name) {
            return Err(self
                .input
                .error(format!("Routine {} is already defined", json!(name))));
        }
        let mut routine = json!({"params":params});
        if param_types.iter().any(|kind| kind != "integer") {
            routine["paramTypes"] = json!(param_types);
        }
        self.line()?;
        if kind == "def" {
            self.input.need("return")?;
            routine["result"] = self.value()?;
            self.line()?;
        } else {
            routine["body"] = self.body(0)?;
        }
        self.input.need("end")?;
        routines.insert(name, routine);
        Ok(())
    }

    fn event(&mut self) -> Result<String> {
        if matches!(self.input.text(), "after" | "every")
            && self
                .input
                .tokens
                .get(self.input.cursor + 1)
                .is_some_and(|token| token.kind == Kind::Number)
        {
            let mode = self.input.name(false)?;
            let seconds = self.input.number(false)?;
            let ticks = (seconds
                .as_f64()
                .or_else(|| seconds["real"].as_f64())
                .unwrap()
                * 60.0)
                .round();
            self.input.need("seconds")?;
            if !(1.0..=1_296_000.0).contains(&ticks) {
                return Err(self
                    .input
                    .error("Use a timer between one tick and six hours"));
            }
            Ok(format!("{mode}.{ticks}"))
        } else if self.input.eat("controller") {
            let edge = self.input.name(false)?;
            let player = self.input.text();
            if !matches!(player, "1" | "2" | "3" | "4") {
                return Err(self.input.error("Choose player 1 to 4."));
            }
            let name = format!("controller_{edge}.{player}");
            self.input.cursor += 1;
            Ok(name)
        } else if self.input.eat("take") {
            self.input.need("damage")?;
            Ok("damage".into())
        } else if self.input.eat("game") {
            self.input.need("startup")?;
            Ok("game_startup".into())
        } else if self.input.eat("collide") {
            Ok("begin_contact".into())
        } else if self.input.eat("clone") {
            Ok("clone_start".into())
        } else {
            self.qualified(false)
        }
    }

    fn line(&mut self) -> Result<()> {
        if self.input.peek().is_some() && !self.input.eat("\n") {
            return Err(self.input.error("Start a new line"));
        }
        self.newlines();
        Ok(())
    }

    fn newlines(&mut self) {
        while self.input.eat("\n") {}
    }

    fn next(&self, offset: usize) -> &str {
        self.input
            .tokens
            .get(self.input.cursor + offset)
            .map_or("", |token| token.text)
    }

    fn value(&mut self) -> Result<Value> {
        self.input.expression(0, 0)
    }

    fn values(&mut self) -> Result<Vec<Value>> {
        let mut entries = vec![self.value()?];
        while self.input.eat(",") {
            entries.push(self.value()?);
        }
        Ok(entries)
    }

    fn names(&mut self) -> Result<Vec<String>> {
        let mut names = vec![self.input.name(false)?];
        while self.input.eat(",") {
            names.push(self.input.name(false)?);
        }
        Ok(names)
    }

    fn qualified(&mut self, quoted: bool) -> Result<String> {
        let mut name = self.input.name(quoted)?;
        if self.input.eat(".") {
            name.push('.');
            name.push_str(&self.input.name(quoted)?);
        }
        Ok(name)
    }

    fn body(&mut self, depth: u8) -> Result<Value> {
        if depth >= 128 {
            return Err(self.input.error("Statement nesting exceeds 128 levels"));
        }
        let mut rows = Vec::new();
        while !matches!(self.input.text(), "" | "end" | "else" | "elif" | "}") {
            let start = self.input.peek().unwrap().span.start;
            let mut row = self.statement(depth + 1)?;
            if let Some(offsets) = &self.line_offsets {
                row["_debug_line"] = offsets.partition_point(|offset| *offset <= start).into();
            }
            rows.push(row);
            if self.input.text() != "}" {
                self.line()?;
            }
        }
        Ok(Value::Array(rows))
    }

    fn statement(&mut self, depth: u8) -> Result<Value> {
        let start = self.input.peek().unwrap().span.start;
        let keyword = self.input.peek().unwrap().text;
        match keyword {
            "init_properties" if self.next(1) == "\n" => {
                self.input.cursor += 1;
                Ok(object([
                    ("op", keyword.into()),
                    ("body", self.nested_body(depth)?),
                ]))
            }
            "property" if variable_name(self.next(1)) && self.next(2) == "=" => {
                self.binding("init_property")
            }
            "let" if self.next(2) == "=" => self.binding("let"),
            "apply_shaders" | "apply_background_shaders" => self.shader_pipeline(keyword),
            "match" if self.match_header() => self.match_block(depth),
            "if" => self.conditions(depth),
            "while" => {
                self.input.cursor += 1;
                let condition = self.value()?;
                Ok(object([
                    ("op", "while".into()),
                    ("condition", condition),
                    ("body", self.nested_body(depth)?),
                ]))
            }
            "for" if self.next(1) == "each" && self.next(2) != "from" => self.for_each(depth),
            "for" if self.next(1) != "(" => self.for_range(depth),
            "repeat"
                if self.next(1) != "("
                    || self.input.tokens[self.input.cursor + 1].span.start > start + 6 =>
            {
                self.input.cursor += 1;
                let times = self.value()?;
                Ok(object([
                    ("op", "repeat".into()),
                    ("times", times),
                    ("body", self.nested_body(depth)?),
                ]))
            }
            "return" | "break" | "continue" => {
                self.input.cursor += 1;
                if self.input.eat("(") {
                    self.input.need(")")?;
                }
                if !matches!(self.input.text(), "" | "\n" | "}") {
                    return Err(self.input.error(format!("Use {keyword} without a value")));
                }
                Ok(json!({"op":keyword}))
            }
            "change" if is_scope(self.next(1)) && self.next(2) == "." => {
                self.input.cursor += 1;
                let name = self.qualified(true)?;
                self.input.need("by")?;
                self.assignment("change", &name)
            }
            _ => self.call_or_assignment(start),
        }
    }

    fn nested_body(&mut self, depth: u8) -> Result<Value> {
        self.line()?;
        let body = self.body(depth)?;
        self.input.need("end")?;
        Ok(body)
    }

    fn binding(&mut self, op: &str) -> Result<Value> {
        self.input.cursor += 1;
        let name = self.input.name(false)?;
        self.input.need("=")?;
        Ok(object([
            ("op", op.into()),
            ("name", name.into()),
            ("value", self.value()?),
        ]))
    }

    fn assignment(&mut self, op: &str, qualified: &str) -> Result<Value> {
        let Some((scope, name)) = qualified
            .split_once('.')
            .filter(|(scope, _)| is_scope(scope))
        else {
            return Err(self.input.error("Use a variable scope before the name"));
        };
        Ok(object([
            ("op", op.into()),
            ("scope", scope.into()),
            ("name", name.into()),
            ("value", self.value()?),
        ]))
    }

    fn call_or_assignment(&mut self, start: usize) -> Result<Value> {
        let quoted = self.input.text().starts_with('`');
        let name = self.qualified(true)?;
        if self.input.eat("=") {
            return self.assignment("set", &name);
        }
        let mut args = self.input.args(1)?;
        if !quoted {
            if name == "wait" && args.len() == 1 {
                return Ok(object([("op", "wait".into()), ("ticks", args.remove(0))]));
            }
            if name == "wait_seconds" {
                if args.len() != 1 {
                    return Err(self
                        .input
                        .error("wait_seconds takes one duration in seconds"));
                }
                return Ok(object([
                    ("op", "wait_seconds".into()),
                    ("seconds", args.remove(0)),
                ]));
            }
        }
        let builtin = name.strip_prefix("builtin.");
        let candidate = builtin
            .or_else(|| (!quoted && !self.procedures.contains(&name)).then_some(name.as_str()));
        if let Some((op, fields)) =
            candidate.and_then(|op| command_fields(op).map(|fields| (op, fields)))
        {
            if args.len() > fields.len() || fields[args.len()..].iter().any(|field| !field.optional)
            {
                return Err(Diagnostic {
                    message: format!("{op} takes {} arguments", fields.len()),
                    span: start..self.input.tokens[self.input.cursor - 1].span.start + 1,
                });
            }
            let mut row = Fields::from_iter([("op".into(), op.into())]);
            let mut args = args.into_iter();
            for field in fields {
                row.insert(field.name.clone(), args.next().unwrap_or(Value::Null));
            }
            Ok(Value::Object(row))
        } else {
            Ok(object([
                ("op", "call".into()),
                ("name", name.into()),
                ("args", Value::Array(args)),
            ]))
        }
    }

    fn shader_pipeline(&mut self, op: &str) -> Result<Value> {
        self.input.cursor += 1;
        self.line()?;
        let mut passes = Vec::new();
        while !self.input.eat("end") {
            self.input.need("shader")?;
            self.input.need("(")?;
            let shader = self.value()?;
            if !shader.is_string() {
                return Err(self.input.error("Choose a shader asset name"));
            }
            let mut parameters = Fields::new();
            while self.input.eat(",") {
                let name = if self.input.text().starts_with('"') {
                    let argument = self.value()?;
                    argument.as_str().map(str::to_owned)
                } else {
                    Some(self.input.name(false)?)
                };
                let Some(name) = name.filter(|name| !parameters.contains_key(name)) else {
                    return Err(self.input.error("Use each shader parameter once"));
                };
                self.input.need(":")?;
                let values = if self.input.eat("[") {
                    let values = self.values()?;
                    self.input.need("]")?;
                    values
                } else {
                    vec![self.value()?]
                };
                parameters.insert(name, Value::Array(values));
            }
            self.input.need(")")?;
            self.line()?;
            passes.push(object([
                ("shader", shader),
                ("parameters", Value::Object(parameters)),
            ]));
            if passes.len() > 8 {
                return Err(self.input.error("Use up to eight passes in a pipeline"));
            }
        }
        Ok(object([
            ("op", op.into()),
            ("passes", Value::Array(passes)),
        ]))
    }

    fn conditions(&mut self, depth: u8) -> Result<Value> {
        let mut branches = Vec::new();
        loop {
            self.input.cursor += 1;
            let condition = self.value()?;
            self.input.eat("then");
            self.line()?;
            branches.push(object([
                ("op", "if".into()),
                ("condition", condition),
                ("body", self.body(depth)?),
            ]));
            if self.input.text() != "elif" {
                break;
            }
        }
        let otherwise = if self.input.eat("else") {
            self.line()?;
            Some(self.body(depth)?)
        } else {
            None
        };
        self.input.need("end")?;
        let mut branch = branches.pop().expect("conditions have an if");
        if let Some(otherwise) = otherwise {
            branch["otherwise"] = otherwise;
        }
        while let Some(mut parent) = branches.pop() {
            parent["otherwise"] = Value::Array(vec![branch]);
            branch = parent;
        }
        Ok(branch)
    }

    fn for_each(&mut self, depth: u8) -> Result<Value> {
        self.input.cursor += 2;
        if self.input.eat("contact") {
            return Ok(object([
                ("op", "for_contact".into()),
                ("body", self.nested_body(depth)?),
            ]));
        }
        if self.input.eat("player") {
            return Ok(object([
                ("op", "for_entity".into()),
                ("by", "players".into()),
                ("body", self.nested_body(depth)?),
            ]));
        }
        self.input.need("entity")?;
        let group = self.input.name(false)?;
        let mut args = self.input.args(1)?;
        let clones = match group.as_str() {
            "clones_of" if args.len() == 1 => "all".into(),
            "clones_of" => return Err(self.input.error("Supply the source entity ID")),
            "of_type" | "with_tag"
                if args.len() == 2
                    && matches!(args[1].as_str(), Some("all" | "non_clones" | "clones")) =>
            {
                args.pop().unwrap()
            }
            "of_type" | "with_tag" => {
                return Err(self
                    .input
                    .error("Supply a type or tag and choose all, non_clones, clones"));
            }
            _ => return Err(self.input.error("Choose of_type, with_tag, or clones_of")),
        };
        Ok(object([
            ("op", "for_entity".into()),
            ("by", group.into()),
            ("match", args.remove(0)),
            ("clones", clones),
            ("body", self.nested_body(depth)?),
        ]))
    }

    fn for_range(&mut self, depth: u8) -> Result<Value> {
        self.input.cursor += 1;
        let name = self.input.name(false)?;
        self.input.need("from")?;
        let first = self.value()?;
        self.input.need("to")?;
        let last = self.value()?;
        let step = if self.input.eat("step") {
            self.value()?
        } else {
            1.into()
        };
        Ok(object([
            ("op", "for_range".into()),
            ("name", name.into()),
            ("first", first),
            ("last", last),
            ("step", step),
            ("body", self.nested_body(depth)?),
        ]))
    }

    fn match_header(&self) -> bool {
        self.input.tokens[self.input.cursor + 1..]
            .iter()
            .take_while(|token| token.kind != Kind::Newline)
            .any(|token| token.text == "{")
            || !matches!(self.next(1), "(" | ".")
    }

    fn match_block(&mut self, depth: u8) -> Result<Value> {
        self.input.cursor += 1;
        let subject = self.value()?;
        self.input.need("{")?;
        self.line()?;
        let mut arms = Vec::new();
        let mut wildcard = false;
        while !self.input.eat("}") {
            if wildcard {
                return Err(self.input.error("The wildcard arm must come last"));
            }
            wildcard = self.input.eat("_");
            let patterns = if wildcard {
                Value::Null
            } else {
                let mut patterns = Vec::new();
                loop {
                    let start = self.input.error("").span.start;
                    let value = self.input.expression(4, 0)?;
                    if !constant(&value)
                        && value["constant"].is_null()
                        && value["variant"].is_null()
                    {
                        return Err(Diagnostic {
                            message: "Use a literal or a const for a match pattern".into(),
                            span: start..self.input.tokens[self.input.cursor - 1].span.end,
                        });
                    }
                    patterns.push(value);
                    if !self.input.eat("|") {
                        break;
                    }
                }
                Value::Array(patterns)
            };
            self.input.need("=>")?;
            self.input.need("{")?;
            self.newlines();
            let body = self.body(depth)?;
            self.input.need("}")?;
            self.input.eat(",");
            arms.push(object([("patterns", patterns), ("body", body)]));
            if self.input.text() != "}" {
                self.line()?;
            }
        }
        if arms.is_empty() {
            return Err(self.input.error("Add at least one match arm"));
        }
        Ok(object([
            ("op", "match".into()),
            ("subject", subject),
            ("arms", Value::Array(arms)),
        ]))
    }
}

fn constant(value: &Value) -> bool {
    match value {
        Value::Number(number) => number
            .as_i64()
            .is_some_and(|number| number.unsigned_abs() <= 9_007_199_254_740_991),
        Value::String(text) => text.len() <= 4096,
        Value::Bool(_) => true,
        Value::Object(value) => value.len() == 1 && value.get("real").is_some_and(Value::is_number),
        _ => false,
    }
}

fn is_scope(scope: &str) -> bool {
    matches!(
        scope,
        "local"
            | "global"
            | "flag"
            | "local_real"
            | "global_real"
            | "local_bool"
            | "global_bool"
            | "local_string"
            | "global_string"
            | "static"
            | "static_real"
            | "static_bool"
            | "static_string"
    )
}

pub(crate) fn valid_event(name: &str) -> bool {
    if EVENTS.contains(&name) {
        return true;
    }
    let Some((kind, key)) = name.split_once('.') else {
        return false;
    };
    match kind {
        "received" | "pressed" | "released" => variable_name(key),
        "controller_connected" | "controller_disconnected" => matches!(key, "1" | "2" | "3" | "4"),
        "after" | "every" => {
            !key.starts_with('0')
                && key.bytes().all(|b| b.is_ascii_digit())
                && key
                    .parse::<u32>()
                    .is_ok_and(|ticks| (1..=1_296_000).contains(&ticks))
        }
        _ => false,
    }
}

fn migrate_entity_queries(value: &mut Value) {
    match value {
        Value::Array(values) => values.iter_mut().for_each(migrate_entity_queries),
        Value::Object(fields) => {
            if let Some(name) = fields.get("call").and_then(Value::as_str) {
                let old = name == "entity.nearest";
                if let Some(replacement) = match name {
                    "entity.find" => Some("entity.original_named"),
                    "entity.named" => Some("entity.original_named"),
                    "entity.nearest" => Some("entity.nearest_tagged"),
                    "entity.touching" => Some("entity.touching_me"),
                    _ => None,
                } {
                    fields.insert("call".into(), replacement.into());
                    if old
                        && let Some(args) = fields.get_mut("args").and_then(Value::as_array_mut)
                        && args.len() == 2
                    {
                        args.push("all".into());
                    }
                }
            }
            fields.values_mut().for_each(migrate_entity_queries);
        }
        _ => (),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_demo_and_example_scripts() {
        for source in [
            include_str!("../../demo/scripts/sprites/guardian.ws"),
            include_str!("../../demo/scripts/modules/score.ws"),
            include_str!("../../examples/climb-ducky-climb/scripts/game.ws"),
            include_str!("../../examples/climb-ducky-climb/scripts/sprites/duck.ws"),
            include_str!("../../examples/climb-ducky-climb/scripts/modules/motion.ws"),
            include_str!("../../examples/climb-ducky-climb/scripts/modules/hud.ws"),
        ] {
            parse_script(source).unwrap();
        }
    }

    #[test]
    fn keeps_enum_order_and_detached_blocks() {
        let script = parse_script(concat!(
            "enum Order { zulu, alpha(string) }\n",
            "on tick\n",
            "change global.points by 1\n",
            "end\n",
            "#@detached {\"type\":\"orphan\"}\n",
        ))
        .unwrap();
        assert_eq!(
            script["types"]["Order"]["members"]
                .as_object()
                .unwrap()
                .keys()
                .collect::<Vec<_>>(),
            ["zulu", "alpha"]
        );
        assert_eq!(script["events"]["tick"][0]["op"], "change");
        assert_eq!(script["detached"][0]["type"], "orphan");
    }

    #[test]
    fn permits_multiline_calls_conditions_and_shader_vectors() {
        let flat = "proc move(x: real, y: real)\n velocity(x, y)\nend\non tick\n if (entity.grounded and (entity.vx_real > 0)) then\n move(2, 3)\n end\nend\non init\n apply_shaders\n shader(\"preset:rain\", tint: [0, 1, 2])\n end\nend\n";
        let wrapped = "proc move(\n x: real,\n y: real\n)\n velocity(\n x, # horizontal\n y\n )\nend\non tick\n if (entity.grounded\n and (entity.vx_real > 0)) then\n move(2, \n 3)\n end\nend\non init\n apply_shaders\n shader(\"preset:rain\", tint: [\n0,\n1,\n2\n])\n end\nend\n";
        assert_eq!(parse_script(flat).unwrap(), parse_script(wrapped).unwrap());
        assert!(parse_script("on tick\n velocity 2\n 3\nend\n").is_err());
    }

    #[test]
    fn distinguishes_user_procedures_from_engine_commands() {
        let script =
            parse_script("on tick\nwalk()\nbuiltin.walk(2)\nend\nproc walk()\nend").unwrap();
        assert_eq!(
            script["events"]["tick"][0],
            json!({"op":"call", "name":"walk", "args":[]})
        );
        assert_eq!(script["events"]["tick"][1]["op"], "walk");
    }
}

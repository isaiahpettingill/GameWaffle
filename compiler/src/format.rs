//! Format the Blockly authoring representation as WaffleScript.

use crate::{bytecode::command_fields, expression::variable_name};
use serde_json::Value;
type Result<T> = std::result::Result<T, String>;

const KEYWORDS: &[&str] = &[
    "true",
    "false",
    "none",
    "not",
    "and",
    "or",
    "R",
    "controller_connected",
    "if",
    "while",
    "repeat",
    "end",
    "else",
    "elif",
    "match",
    "wait",
    "wait_seconds",
    "init_properties",
    "apply_shaders",
    "apply_background_shaders",
    "return",
    "break",
    "continue",
];

pub fn format_script(script: &Value) -> Result<String> {
    let mut output = Formatter {
        script,
        lines: Vec::new(),
    };
    output.script()?;
    Ok(output.lines.join("\n"))
}

fn name(value: &str, unqualified: bool) -> String {
    if variable_name(value) && (!unqualified || !KEYWORDS.contains(&value)) {
        return value.into();
    }
    format!("`{}`", value.replace('\\', "\\\\").replace('`', "\\`"))
}

fn call(value: &str) -> String {
    if value.contains('.') {
        value
            .split('.')
            .map(|part| name(part, false))
            .collect::<Vec<_>>()
            .join(".")
    } else {
        name(value, true)
    }
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}
fn fields(value: &Value) -> impl Iterator<Item = (&String, &Value)> {
    value.as_object().into_iter().flatten()
}
fn text(value: &Value) -> Result<&str> {
    value
        .as_str()
        .ok_or("Expected a script name or string".into())
}

fn args(values: &[Value]) -> Result<String> {
    Ok(values
        .iter()
        .map(expression)
        .collect::<Result<Vec<_>>>()?
        .join(", "))
}

fn expression(value: &Value) -> Result<String> {
    if value.is_null() {
        return Ok("none".into());
    }
    if !value.is_object() {
        return Ok(value.to_string());
    }
    if let Some(real) = value.get("real") {
        let text = real.to_string();
        return Ok(if text.contains(['.', 'e', 'E']) {
            text
        } else {
            text + ".0"
        });
    }
    if let Some(variant) = value.get("variant") {
        let keys = list(variant).iter().map(text).collect::<Result<Vec<_>>>()?;
        let mut out = keys.join("::");
        let params = list(&value["args"]);
        if !params.is_empty() {
            out.push_str(&format!("({})", args(params)?));
        }
        return Ok(out);
    }
    if let Some(callee) = value["call"].as_str() {
        return Ok(format!("{}({})", call(callee), args(list(&value["args"]))?));
    }
    if let Some(param) = value["param"].as_str() {
        return Ok(name(param, true));
    }
    if value["contact"] == true {
        return Ok("contact.entity".into());
    }
    if value["selectedEntity"] == true {
        return Ok("each.entity".into());
    }
    if let Some(field) = value["constant"].as_str() {
        return Ok(format!("const.{}", name(field, false)));
    }
    if let Some(field) = value["get"].as_str() {
        return Ok(format!("{}.{}", text(&value["scope"])?, name(field, false)));
    }
    if let Some(field) = value["text"].as_str() {
        return Ok(if variable_name(field) {
            format!("R.{field}")
        } else {
            format!("R[{}]", value["text"])
        });
    }
    for (field, scope) in [
        ("actor", "entity"),
        ("pressed", "pressed"),
        ("released", "released"),
        ("action", "action"),
        ("button", "button"),
        ("item", "item"),
    ] {
        if let Some(key) = value[field].as_str() {
            return Ok(format!("{scope}.{key}"));
        }
    }
    let op = text(&value["calc"])?;
    let left = expression(&value["left"])?;
    if op == "not" {
        return Ok(format!("(not {left})"));
    }
    if op == "bit_not" {
        return Ok(format!("~({left})"));
    }
    if op == "negate" {
        return Ok(format!("-({left})"));
    }
    if matches!(
        op,
        "abs"
            | "to_real"
            | "to_integer"
            | "floor"
            | "ceil"
            | "round"
            | "trunc"
            | "sqrt"
            | "sin"
            | "cos"
            | "tan"
            | "asin"
            | "acos"
            | "atan"
            | "log"
            | "exp"
    ) {
        return Ok(format!("math.{op}({left})"));
    }
    let right = expression(&value["right"])?;
    if matches!(op, "min" | "max" | "atan2" | "pow") {
        return Ok(format!("math.{op}({left}, {right})"));
    }
    let symbol = match op {
        "add" => "+",
        "subtract" => "-",
        "multiply" => "*",
        "divide" => "/",
        "remainder" => "%",
        "integer_divide" => "//",
        "equal" => "==",
        "not_equal" => "!=",
        "less" => "<",
        "less_equal" => "<=",
        "greater" => ">",
        "greater_equal" => ">=",
        "and" => "and",
        "or" => "or",
        "bit_and" => "&",
        "bit_or" => "|",
        "bit_xor" => "^",
        "shift_left" => "<<",
        "shift_right" => ">>",
        _ => return Err(format!("Unknown operation: {op}")),
    };
    Ok(format!("({left} {symbol} {right})"))
}

struct Formatter<'a> {
    script: &'a Value,
    lines: Vec<String>,
}

impl Formatter<'_> {
    fn line(&mut self, level: usize, line: impl std::fmt::Display) {
        self.lines.push(format!("{}{line}", "  ".repeat(level)));
    }

    fn script(&mut self) -> Result<()> {
        let script = self.script;
        for module in list(&script["imports"]) {
            self.line(0, format!("use {}", text(module)?));
        }
        for (id, definition) in fields(&script["types"]) {
            self.line(0, format!("{} {id} {{", text(&definition["kind"])?));
            for (member, payload) in fields(&definition["members"]) {
                let values = list(payload).iter().map(text).collect::<Result<Vec<_>>>()?;
                let payload = if values.is_empty() {
                    String::new()
                } else {
                    format!("({})", values.join(", "))
                };
                self.line(1, format!("{member}{payload},"));
            }
            self.line(0, "}");
            self.line(0, "");
        }
        let declarations = &script["declarations"];
        for (kind, group) in [
            ("global", "globals"),
            ("flag", "flags"),
            ("event", "events"),
            ("resource", "resources"),
        ] {
            for (id, value) in fields(&declarations[group]) {
                self.line(
                    0,
                    format!("{kind} {} = {}", name(id, false), expression(value)?),
                );
            }
        }
        for (id, keys) in fields(&declarations["controls"]) {
            let values = list(keys).iter().map(text).collect::<Result<Vec<_>>>()?;
            self.line(0, format!("input {id} = {}", values.join(", ")));
        }
        for (id, menu) in fields(&declarations["menus"]) {
            let variant = if menu["fullScreen"] == true {
                "menu_screen"
            } else {
                "menu"
            };
            let values = std::iter::once(&menu["title"])
                .chain(list(&menu["options"]))
                .map(expression)
                .collect::<Result<Vec<_>>>()?;
            self.line(0, format!("{variant} {id} = {}", values.join(", ")));
        }
        let collections = &script["collections"];
        for (id, properties) in fields(&collections["types"]) {
            self.line(0, format!("object {id}"));
            for (key, property) in fields(properties) {
                let mut line = format!("{key}: {}", text(&property["type"])?);
                if let Some(value) = property.get("default") {
                    line.push_str(&format!(" = {}", expression(value)?));
                }
                self.line(1, line);
            }
            self.line(0, "end");
            self.line(0, "");
        }
        for (id, objects) in fields(&collections["inventories"]) {
            let objects = list(objects).iter().map(text).collect::<Result<Vec<_>>>()?;
            self.line(0, format!("inventory {id}: {}", objects.join(", ")));
        }
        for (id, kind) in fields(&collections["arrays"]) {
            self.line(0, format!("array {id}: {}", text(kind)?));
        }
        for (key, keyword) in [
            ("game", "game_properties"),
            ("players", "player_properties"),
        ] {
            if let Some(ty) = collections[key].as_str() {
                self.line(0, format!("{keyword}: {ty}"));
            }
        }
        for (id, value) in fields(&script["constants"]) {
            self.line(
                0,
                format!("const {} = {}", name(id, false), expression(value)?),
            );
        }
        if script["constants"]
            .as_object()
            .is_some_and(|map| !map.is_empty())
        {
            self.line(0, "");
        }
        for (id, routine) in fields(&script["routines"]) {
            let procedure = routine["body"].is_array();
            let keyword = if procedure && routine["returnType"].is_null() { "proc" } else { "def" };
            let parameters = list(&routine["params"])
                .iter()
                .enumerate()
                .map(|(index, value)| {
                    let parameter = name(text(value)?, true);
                    let kind = routine["paramTypes"][index].as_str().unwrap_or("integer");
                    Ok(if kind == "integer" {
                        parameter
                    } else {
                        format!("{parameter}: {kind}")
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            self.line(
                0,
                format!("{keyword} {}({}){}", name(id, true), parameters.join(", "), routine["returnType"].as_str().map(|kind|format!(": {kind}")).unwrap_or_default()),
            );
            if procedure {
                self.body(list(&routine["body"]), 1)?;
            } else {
                self.line(1, format!("return {}", expression(&routine["result"])?));
            }
            self.line(0, "end");
            self.line(0, "");
        }
        for (event, rows) in fields(&script["events"]) {
            self.line(0, format!("on {}", format_event(event)));
            self.body(list(rows), 1)?;
            self.line(0, "end");
            self.line(0, "");
        }
        for block in list(&script["detached"]) {
            self.line(0, format!("#@detached {block}"));
        }
        Ok(())
    }

    fn body(&mut self, rows: &[Value], level: usize) -> Result<()> {
        if level > 128 {
            return Err("Statement nesting exceeds 128 levels".into());
        }
        for row in rows {
            let op = text(&row["op"])?;
            let expr = |field| expression(&row[field]);
            let key = |field| text(&row[field]);
            let line = match op {
                "init_properties" => {
                    self.nested(level, "init_properties", &row["body"])?;
                    continue;
                }
                "apply_shaders" | "apply_background_shaders" => {
                    self.line(level, op);
                    for pass in list(&row["passes"]) {
                        let mut args = vec![expression(&pass["shader"])?];
                        for (key, values) in fields(&pass["parameters"]) {
                            let values = list(values);
                            let value = if values.len() == 1 {
                                expression(&values[0])?
                            } else {
                                format!("[{}]", crate::format::args(values)?)
                            };
                            let key = if variable_name(key) {
                                key.to_owned()
                            } else {
                                Value::from(key.clone()).to_string()
                            };
                            args.push(format!("{key}: {value}"));
                        }
                        self.line(level + 1, format!("shader({})", args.join(", ")));
                    }
                    self.line(level, "end");
                    continue;
                }
                "if" => {
                    let mut branch = row;
                    let mut keyword = "if";
                    loop {
                        self.line(
                            level,
                            format!("{keyword} {} then", expression(&branch["condition"])?),
                        );
                        self.body(list(&branch["body"]), level + 1)?;
                        if let [next] = list(&branch["otherwise"])
                            && next["op"] == "if"
                        {
                            branch = next;
                            keyword = "elif";
                            continue;
                        }
                        if branch["otherwise"].is_array() {
                            self.line(level, "else");
                            self.body(list(&branch["otherwise"]), level + 1)?;
                        }
                        break;
                    }
                    self.line(level, "end");
                    continue;
                }
                "match" => {
                    self.line(level, format!("match {} {{", expr("subject")?));
                    for arm in list(&row["arms"]) {
                        let pattern = if arm["patterns"].is_null() {
                            "_".into()
                        } else {
                            list(&arm["patterns"])
                                .iter()
                                .map(expression)
                                .collect::<Result<Vec<_>>>()?
                                .join(" | ")
                        };
                        self.line(level + 1, format!("{pattern} => {{"));
                        self.body(list(&arm["body"]), level + 2)?;
                        self.line(level + 1, "},");
                    }
                    self.line(level, "}");
                    continue;
                }
                "while" | "repeat" => {
                    let value = expr(if op == "while" { "condition" } else { "times" })?;
                    self.nested(level, format!("{op} {value}"), &row["body"])?;
                    continue;
                }
                "for_range" => {
                    let step = if row["step"].is_null() || row["step"] == 1 {
                        String::new()
                    } else {
                        format!(" step {}", expr("step")?)
                    };
                    self.nested(
                        level,
                        format!(
                            "for {} from {} to {}{step}",
                            key("name")?,
                            expr("first")?,
                            expr("last")?
                        ),
                        &row["body"],
                    )?;
                    continue;
                }
                "for_contact" | "for_entity" => {
                    let header = match row["by"].as_str() {
                        _ if op == "for_contact" => "for each contact".into(),
                        Some("players") => "for each player".into(),
                        Some("clones_of") => {
                            format!("for each entity clones_of({})", expr("match")?)
                        }
                        Some(group) => format!(
                            "for each entity {group}({}, {})",
                            expr("match")?,
                            expression(row.get("clones").unwrap_or(&Value::from("all")))?
                        ),
                        None => return Err("Choose an entity group".into()),
                    };
                    self.nested(level, header, &row["body"])?;
                    continue;
                }
                "init_property" => format!("property {} = {}", key("name")?, expr("value")?),
                "let" => format!("let {} = {}", key("name")?, expr("value")?),
                "set" => format!(
                    "{}.{} = {}",
                    key("scope")?,
                    name(key("name")?, false),
                    expr("value")?
                ),
                "change" => format!(
                    "change {}.{} by {}",
                    key("scope")?,
                    name(key("name")?, false),
                    expr("value")?
                ),
                "wait" => format!("wait({})", expr("ticks")?),
                "wait_seconds" => format!("wait_seconds({})", expr("seconds")?),
                "return" if row.get("value").is_some() => format!("return {}", expression(&row["value"])?),
                "return" | "break" | "continue" => op.into(),
                "call" => format!("{}({})", call(key("name")?), args(list(&row["args"]))?),
                _ => {
                    let fields =
                        command_fields(op).ok_or_else(|| format!("Unknown block: {op}"))?;
                    let inputs = fields
                        .iter()
                        .filter(|field| {
                            (field.name != "playback"
                                || !matches!(op, "set_room_music" | "set_room_ambience")
                                || row["playback"] == "restart")
                                && (op != "set_room_exit" || field.name != "seamless"
                                    || (!row["seamless"].is_null() && row["seamless"] != true))
                        })
                        .map(|field| {
                            let fallback = if field.optional {
                                &Value::Null
                            } else {
                                &field.fallback
                            };
                            expression(row.get(&field.name).unwrap_or(fallback))
                        })
                        .collect::<Result<Vec<_>>>()?;
                    let prefix = if self.script["routines"][op]["body"].is_array() {
                        "builtin."
                    } else {
                        ""
                    };
                    format!("{prefix}{op}({})", inputs.join(", "))
                }
            };
            self.line(level, line);
        }
        Ok(())
    }

    fn nested(&mut self, level: usize, header: impl std::fmt::Display, rows: &Value) -> Result<()> {
        self.line(level, header);
        self.body(list(rows), level + 1)?;
        self.line(level, "end");
        Ok(())
    }
}

fn format_event(event: &str) -> String {
    match event {
        "game_startup" => "game startup".into(),
        "clone_start" => "clone".into(),
        "damage" => "take damage".into(),
        _ => {
            if let Some((kind, value)) = event.split_once('.') {
                if matches!(kind, "controller_connected" | "controller_disconnected")
                    && matches!(value, "1" | "2" | "3" | "4")
                {
                    return format!("{} {value}", kind.replace('_', " "));
                }
                if matches!(kind, "after" | "every")
                    && let Ok(ticks) = value.parse::<u32>()
                    && ticks > 0
                    && ticks <= 1296000
                {
                    let seconds = format!("{:.6}", f64::from(ticks) / 60.0);
                    return format!(
                        "{kind} {} seconds",
                        seconds.trim_end_matches('0').trim_end_matches('.')
                    );
                }
            }
            event.into()
        }
    }
}

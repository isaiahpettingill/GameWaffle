use serde_json::Value;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

pub fn basename(name: &str) -> String {
    let mut stem = String::new();
    let mut separator = false;
    for c in name
        .nfkd()
        .flat_map(char::to_lowercase)
        .filter(|c| !is_combining_mark(*c))
    {
        if c.is_ascii_alphanumeric() {
            if separator && !stem.is_empty() {
                stem.push('-');
            }
            stem.push(c);
            if stem.len() >= 56 {
                stem.truncate(56);
                break;
            }
            separator = false;
        } else {
            separator = true;
        }
    }
    if stem.ends_with('-') {
        stem.pop();
    }
    if stem.is_empty() {
        return "game".into();
    }
    let reserved = matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
        || (stem.len() == 4
            && (stem.starts_with("com") || stem.starts_with("lpt"))
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        stem.push_str("-game");
    }
    stem
}

pub fn resource(label: &str, fallback: &str, collections: &[&Value]) -> String {
    let mut stem = String::new();
    let mut separator = false;
    for c in label
        .nfkd()
        .flat_map(char::to_lowercase)
        .filter(|c| !is_combining_mark(*c))
    {
        if c.is_ascii_alphanumeric() || c == '_' {
            if separator && !stem.is_empty() {
                stem.push('_');
            }
            stem.push(c);
            separator = false;
        } else {
            separator = true;
        }
    }
    let stem = stem.trim_matches('_');
    let stem = &stem[..stem.len().min(48)];
    let base = if stem.starts_with(|c: char| c.is_ascii_lowercase())
        && !matches!(stem, "constructor" | "prototype")
    {
        stem
    } else {
        fallback
    };
    unique(base, '_', "", |value| {
        collections
            .iter()
            .any(|collection| collection.get(value).is_some())
    })
}

pub fn unique(
    base: &str,
    separator: char,
    extension: &str,
    exists: impl Fn(&str) -> bool,
) -> String {
    let mut name = format!("{base}{extension}");
    for suffix in 2.. {
        if !exists(&name) {
            break;
        }
        name = format!("{base}{separator}{suffix}{extension}");
    }
    name
}

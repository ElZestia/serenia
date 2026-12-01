//! OpenAPI 3.0/3.1 documents (JSON or YAML) as a collection. Bodies come from examples, else are sampled from the schema.

use super::{ImportResult, ImportedCollection, ImportedFolder, ImportedItem};
use crate::model::{ApiKeyIn, Auth, Body, FormField, FormKind, KeyValue, Request};
use anyhow::Result;
use serde_json::{Map, Value};

const METHODS: &[&str] = &["get", "put", "post", "delete", "patch", "head", "options", "trace"];

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// One level of local `$ref` (`#/...`) resolution.
fn resolve(v: &Value, doc: &Value) -> Value {
    match v.get("$ref").and_then(Value::as_str).and_then(|r| r.strip_prefix('#')) {
        Some(pointer) => doc.pointer(pointer).cloned().unwrap_or_else(|| v.clone()),
        None => v.clone(),
    }
}

/// Follow `$ref` chains (local only), with a cap against cycles.
fn deref(v: &Value, doc: &Value) -> Value {
    let mut cur = v.clone();
    for _ in 0..8 {
        let next = resolve(&cur, doc);
        if next == cur {
            break;
        }
        cur = next;
    }
    cur
}

/// A sample value for a schema: its example/default/first enum value, else built from its type. Depth-limited for recursive schemas.
fn sample(schema: &Value, doc: &Value, depth: u8) -> Value {
    let s = deref(schema, doc);
    if depth == 0 {
        return Value::Null;
    }
    if let Some(v) = s.get("example").or_else(|| s.get("default")).or_else(|| s.get("const")).or_else(|| s.get("enum").and_then(|e| e.get(0))) {
        return v.clone();
    }
    if let Some(parts) = s.get("allOf").and_then(Value::as_array) {
        let mut out = Map::new();
        for part in parts {
            if let Value::Object(o) = sample(part, doc, depth - 1) {
                out.extend(o);
            }
        }
        return Value::Object(out);
    }
    if let Some(first) = ["oneOf", "anyOf"].iter().find_map(|k| s.get(k).and_then(Value::as_array)).and_then(|a| a.first()) {
        return sample(first, doc, depth - 1);
    }
    let ty = s.get("type").and_then(|t| t.as_str().or_else(|| t.get(0).and_then(Value::as_str))).unwrap_or(if s.get("properties").is_some() { "object" } else { "" });
    match ty {
        "object" => Value::Object(
            s.get("properties").and_then(Value::as_object).map(|props| props.iter().map(|(k, v)| (k.clone(), sample(v, doc, depth - 1))).collect()).unwrap_or_default(),
        ),
        "array" => Value::Array(s.get("items").map(|i| vec![sample(i, doc, depth - 1)]).unwrap_or_default()),
        "integer" | "number" => Value::from(0),
        "boolean" => Value::Bool(false),
        "string" => Value::String(
            match s.get("format").and_then(Value::as_str) {
                Some("date-time") => "2024-01-01T00:00:00Z",
                Some("date") => "2024-01-01",
                Some("uuid") => "00000000-0000-0000-0000-000000000000",
                Some("email") => "user@example.com",
                _ => "string",
            }
            .into(),
        ),
        _ => Value::Null,
    }
}

fn security_auth(doc: &Value) -> Auth {
    let scheme_name = doc
        .get("security")
        .and_then(Value::as_array)
        .and_then(|reqs| reqs.first())
        .and_then(Value::as_object)
        .and_then(|req| req.keys().next().cloned());
    let Some(name) = scheme_name else { return Auth::None };
    let Some(scheme) = doc.pointer("/components/securitySchemes").and_then(|s| s.get(&name)) else {
        return Auth::None;
    };
    let kind = scheme.get("type").and_then(Value::as_str).unwrap_or("");
    let http_scheme = scheme.get("scheme").and_then(Value::as_str).unwrap_or("").to_lowercase();
    match (kind, http_scheme.as_str()) {
        ("http", "bearer") => Auth::Bearer { token: "{{token}}".into() },
        ("http", "basic") => Auth::Basic { username: "{{username}}".into(), password: "{{password}}".into() },
        ("apiKey", _) => Auth::ApiKey {
            key: scheme.get("name").map(text).unwrap_or_default(),
            value: "{{apiKey}}".into(),
            location: if scheme.get("in").and_then(Value::as_str) == Some("query") { ApiKeyIn::Query } else { ApiKeyIn::Header },
        },
        _ => Auth::None,
    }
}

fn example_of(p: &Value, doc: &Value) -> String {
    let explicit = p.get("example").or_else(|| p.get("examples").and_then(Value::as_object).and_then(first_example_value_ref));
    match (explicit, p.get("schema")) {
        (Some(v), _) => text(v),
        (None, Some(schema)) => text(&sample(schema, doc, 6)),
        _ => String::new(),
    }
}

fn first_example_value_ref(examples: &Map<String, Value>) -> Option<&Value> {
    examples.values().next().and_then(|e| e.get("value"))
}

/// Body from the media type's example (or first `examples` value), else a sample built from its schema.
fn body_of(rb: &Value, doc: &Value) -> Body {
    let rb = resolve(rb, doc);
    let Some(content) = rb.get("content").and_then(Value::as_object) else { return Body::None };
    for (media, m) in content {
        let m = resolve(m, doc);
        let example = m
            .get("example")
            .cloned()
            .or_else(|| m.get("examples").and_then(Value::as_object).and_then(first_example_value))
            .or_else(|| m.get("schema").map(|schema| sample(schema, doc, 6)).filter(|v| !v.is_null()));
        let Some(example) = example else { continue };
        return match (media.as_str(), &example) {
            ("application/x-www-form-urlencoded", Value::Object(fields)) => Body::Urlencoded {
                fields: fields.iter().map(|(k, v)| KeyValue::new(k, &text(v))).collect(),
            },
            ("multipart/form-data", Value::Object(fields)) => {
                let schema = m.get("schema").map(|s| deref(s, doc)).unwrap_or(Value::Null);
                Body::FormData {
                    fields: fields
                        .iter()
                        .map(|(k, v)| {
                            // `format: binary` (or an array of them) is a file upload; the user picks the file.
                            let prop = schema.pointer(&format!("/properties/{k}")).map(|p| deref(p, doc)).unwrap_or(Value::Null);
                            let binary = |p: &Value| p.get("format").and_then(Value::as_str) == Some("binary");
                            let is_file = binary(&prop) || prop.get("items").is_some_and(|i| binary(&deref(i, doc)));
                            FormField {
                                key: k.clone(),
                                value: if is_file { String::new() } else { text(v) },
                                kind: if is_file { FormKind::File } else { FormKind::Text },
                                content_type: None,
                                enabled: true,
                            }
                        })
                        .collect(),
                }
            }
            (_, Value::String(s)) => Body::Raw { content_type: media.clone(), text: s.clone() },
            _ => Body::Raw {
                content_type: media.clone(),
                text: serde_json::to_string_pretty(&example).unwrap_or_default(),
            },
        };
    }
    Body::None
}

fn first_example_value(examples: &Map<String, Value>) -> Option<Value> {
    examples.values().next().and_then(|e| e.get("value")).cloned()
}

fn operation(method: &str, path: &str, op: &Value, path_params: &[Value], doc: &Value) -> Request {
    let name = op
        .get("summary")
        .and_then(Value::as_str)
        .or_else(|| op.get("operationId").and_then(Value::as_str))
        .map(str::to_string)
        .unwrap_or_else(|| format!("{} {path}", method.to_uppercase()));
    let mut req = Request::new(&name);
    req.method = method.to_uppercase();
    req.url = format!("{{{{baseUrl}}}}{}", path.replace('{', "{{").replace('}', "}}"));

    let op_params = op.get("parameters").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    for p in path_params.iter().chain(op_params.iter()).map(|p| resolve(p, doc)) {
        let key = p.get("name").map(text).unwrap_or_default();
        let value = example_of(&p, doc);
        // Required ones are on; optional ones are listed but off.
        let enabled = p.get("required").and_then(Value::as_bool).unwrap_or(false);
        match p.get("in").and_then(Value::as_str) {
            Some("query") => req.params.push(KeyValue { key, value, enabled }),
            Some("header") => req.headers.push(KeyValue { key, value, enabled }),
            _ => {}
        }
    }
    if let Some(rb) = op.get("requestBody") {
        req.body = body_of(rb, doc);
    }
    req
}

pub fn import(text_in: &str) -> Result<ImportResult> {
    let doc: Value = match serde_json::from_str(text_in) {
        Ok(v) => v,
        Err(_) => serde_yaml_ng::from_str(text_in)?,
    };
    let name = doc.pointer("/info/title").and_then(Value::as_str).unwrap_or("Imported API").to_string();
    let mut summary = vec![];
    let base_url = match doc.pointer("/servers/0/url").and_then(Value::as_str) {
        Some(url) => url.to_string(),
        None => {
            summary.push("No servers in spec; set {{baseUrl}}".into());
            String::new()
        }
    };
    let mut items: Vec<ImportedItem> = vec![];
    let empty = Map::new();
    let paths = doc.get("paths").and_then(Value::as_object).unwrap_or(&empty);
    for (path, item) in paths {
        let path_params = item.get("parameters").and_then(Value::as_array).cloned().unwrap_or_default();
        for method in METHODS {
            let Some(op) = item.get(method) else { continue };
            let request = operation(method, path, op, &path_params, &doc);
            match op.get("tags").and_then(Value::as_array).and_then(|t| t.first()).and_then(Value::as_str) {
                Some(tag) => folder_mut(&mut items, tag).items.push(ImportedItem::Request(request)),
                None => items.push(ImportedItem::Request(request)),
            }
        }
    }
    Ok(ImportResult {
        collection: ImportedCollection {
            name,
            auth: security_auth(&doc),
            variables: vec![KeyValue::new("baseUrl", &base_url)],
            items,
        },
        summary,
    })
}

/// The folder for `tag`, created at its first appearance.
fn folder_mut<'a>(items: &'a mut Vec<ImportedItem>, tag: &str) -> &'a mut ImportedFolder {
    let idx = items
        .iter()
        .position(|i| matches!(i, ImportedItem::Folder(f) if f.name == tag))
        .unwrap_or_else(|| {
            items.push(ImportedItem::Folder(ImportedFolder { name: tag.into(), auth: Auth::Inherit, items: vec![] }));
            items.len() - 1
        });
    match &mut items[idx] {
        ImportedItem::Folder(f) => f,
        ImportedItem::Request(_) => unreachable!("index points at a folder"),
    }
}

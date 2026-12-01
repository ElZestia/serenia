//! Postman v2.0/v2.1 collections and Postman environments.

use super::{ImportResult, ImportedCollection, ImportedFolder, ImportedItem};
use crate::model::{ApiKeyIn, Auth, Body, EnvVar, Environment, FormField, FormKind, KeyValue, Request};
use anyhow::{Result, anyhow};
use serde_json::Value;

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn field(v: &Value, key: &str) -> String {
    v.get(key).map(text).unwrap_or_default()
}

fn is_disabled(v: &Value) -> bool {
    v.get("disabled").and_then(Value::as_bool).unwrap_or(false)
}

fn key_values(v: Option<&Value>) -> Vec<KeyValue> {
    v.and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|kv| KeyValue { key: field(kv, "key"), value: field(kv, "value"), enabled: !is_disabled(kv) })
                .collect()
        })
        .unwrap_or_default()
}

/// Postman auth objects look like `{type, bearer: [{key, value}]}`. `None` when there is no auth object.
fn postman_auth(auth: &Value, owner: &str, summary: &mut Vec<String>) -> Option<Auth> {
    let kind = auth.get("type")?.as_str()?;
    let get = |group: &str, key: &str| -> String {
        auth.get(group)
            .and_then(Value::as_array)
            .and_then(|items| items.iter().find(|e| e.get("key").and_then(Value::as_str) == Some(key)))
            .map(|e| field(e, "value"))
            .unwrap_or_default()
    };
    Some(match kind {
        "noauth" => Auth::None,
        "bearer" => Auth::Bearer { token: get("bearer", "token") },
        "basic" => Auth::Basic { username: get("basic", "username"), password: get("basic", "password") },
        "apikey" => Auth::ApiKey {
            key: get("apikey", "key"),
            value: get("apikey", "value"),
            location: if get("apikey", "in") == "query" { ApiKeyIn::Query } else { ApiKeyIn::Header },
        },
        other => {
            summary.push(format!("Dropped unsupported auth \"{other}\" in \"{owner}\""));
            Auth::Inherit
        }
    })
}

fn drop_scripts(item: &Value, owner: &str, summary: &mut Vec<String>) {
    for event in item.get("event").and_then(Value::as_array).into_iter().flatten() {
        let kind = match event.get("listen").and_then(Value::as_str) {
            Some("prerequest") => "pre-request",
            Some("test") => "test",
            _ => continue,
        };
        if event.get("script").is_some_and(|s| !s.is_null()) {
            summary.push(format!("Dropped {kind} script in \"{owner}\""));
        }
    }
}

fn raw_content_type(headers: &[KeyValue], body: &Value) -> String {
    if let Some(h) = headers.iter().find(|h| h.key.eq_ignore_ascii_case("content-type")) {
        return h.value.clone();
    }
    match body.pointer("/options/raw/language").and_then(Value::as_str) {
        Some("json") => "application/json",
        Some("xml") => "application/xml",
        Some("html") => "text/html",
        Some("javascript") => "application/javascript",
        _ => "text/plain",
    }
    .to_string()
}

fn body_of(body: Option<&Value>, headers: &[KeyValue], owner: &str, summary: &mut Vec<String>) -> Body {
    let Some(b) = body.filter(|b| b.is_object()) else { return Body::None };
    match b.get("mode").and_then(Value::as_str).unwrap_or("") {
        "" => Body::None,
        "raw" => Body::Raw { content_type: raw_content_type(headers, b), text: field(b, "raw") },
        "urlencoded" => Body::Urlencoded { fields: key_values(b.get("urlencoded")) },
        "formdata" => Body::FormData {
            fields: b
                .get("formdata")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|f| {
                    let is_file = field(f, "type") == "file";
                    FormField {
                        key: field(f, "key"),
                        value: if is_file { field(f, "src") } else { field(f, "value") },
                        kind: if is_file { FormKind::File } else { FormKind::Text },
                        content_type: Some(field(f, "contentType")).filter(|c| !c.is_empty()),
                        enabled: !is_disabled(f),
                    }
                })
                .collect(),
        },
        "file" => match b.pointer("/file/src").map(text).filter(|s| !s.is_empty()) {
            Some(path) => Body::Binary { path },
            None => Body::None,
        },
        other => {
            summary.push(format!("Dropped {other} body in \"{owner}\""));
            Body::None
        }
    }
}

fn request_of(item: &Value, summary: &mut Vec<String>) -> Request {
    let name = field(item, "name");
    let mut req = Request::new(&name);
    let Some(r) = item.get("request") else { return req };
    if let Some(url) = r.as_str() {
        req.url = url.into();
    } else {
        req.method = Some(field(r, "method")).filter(|m| !m.is_empty()).unwrap_or_else(|| "GET".into()).to_uppercase();
        match r.get("url") {
            Some(Value::String(raw)) => req.url = raw.clone(),
            Some(obj @ Value::Object(_)) => {
                let raw = field(obj, "raw");
                if obj.get("query").is_some() {
                    req.url = raw.split('?').next().unwrap_or_default().to_string();
                    req.params = key_values(obj.get("query"));
                } else {
                    req.url = raw;
                }
            }
            _ => {}
        }
        req.headers = key_values(r.get("header"));
        req.auth = r.get("auth").and_then(|a| postman_auth(a, &name, summary)).unwrap_or(Auth::Inherit);
        req.body = body_of(r.get("body"), &req.headers, &name, summary);
    }
    drop_scripts(item, &name, summary);
    req
}

fn items_of(items: &[Value], summary: &mut Vec<String>) -> Vec<ImportedItem> {
    let mut out = vec![];
    for item in items {
        if let Some(children) = item.get("item").and_then(Value::as_array) {
            let name = field(item, "name");
            let auth = item.get("auth").and_then(|a| postman_auth(a, &name, summary)).unwrap_or(Auth::Inherit);
            drop_scripts(item, &name, summary);
            out.push(ImportedItem::Folder(ImportedFolder { name, auth, items: items_of(children, summary) }));
        } else if item.get("request").is_some() {
            out.push(ImportedItem::Request(request_of(item, summary)));
        }
    }
    out
}

pub fn import_collection(text: &str) -> Result<ImportResult> {
    let v: Value = serde_json::from_str(text)?;
    let info = v.get("info").ok_or_else(|| anyhow!("Not a Postman collection"))?;
    let name = field(info, "name");
    let mut summary = vec![];
    let auth = v.get("auth").and_then(|a| postman_auth(a, &name, &mut summary)).unwrap_or(Auth::None);
    drop_scripts(&v, &name, &mut summary);
    let children = v.get("item").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let items = items_of(children, &mut summary);
    Ok(ImportResult {
        collection: ImportedCollection { name, auth, variables: key_values(v.get("variable")), items },
        summary,
    })
}

pub fn import_environment(text: &str) -> Result<Environment> {
    let v: Value = serde_json::from_str(text)?;
    let variables = v
        .get("values")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|e| e.get("enabled").and_then(Value::as_bool).unwrap_or(true))
        .map(|e| EnvVar {
            name: field(e, "key"),
            value: field(e, "value"),
            secret: field(e, "type") == "secret",
        })
        .collect();
    Ok(Environment { name: field(&v, "name"), variables })
}

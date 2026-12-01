//! `{{name}}` placeholders: build the variable map, substitute in one pass, report what is left.

use crate::model::{Auth, Body, EnvVar, Environment, KeyValue, Request};
use std::collections::HashMap;

pub type Vars = HashMap<String, String>;

/// Collection variables, overridden by the selected environment, overridden by folder variables.
/// `folders` lists each enclosing folder's variables, nearest first, so the nearest folder wins.
/// Disabled variables are skipped. A secret variable with no local value defines nothing.
pub fn build_vars(collection: &[KeyValue], env: Option<&Environment>, folders: &[Vec<KeyValue>]) -> Vars {
    let mut vars = Vars::new();
    for kv in collection.iter().filter(|kv| kv.enabled) {
        vars.insert(kv.key.clone(), kv.value.clone());
    }
    if let Some(env) = env {
        for EnvVar { name, value, secret } in &env.variables {
            if *secret && value.is_empty() {
                continue;
            }
            vars.insert(name.clone(), value.clone());
        }
    }
    for folder in folders.iter().rev() {
        for kv in folder.iter().filter(|kv| kv.enabled) {
            vars.insert(kv.key.clone(), kv.value.clone());
        }
    }
    vars
}

/// Replace `{{name}}` in one pass. Inserted values are never scanned again.
/// Unknown or malformed placeholders stay as they are.
pub fn substitute(text: &str, vars: &Vars) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let resolved = after.find("}}").and_then(|end| vars.get(after[..end].trim()).map(|v| (v, end + 2)));
        match resolved {
            Some((value, used)) => {
                out.push_str(value);
                rest = &after[used..];
            }
            None => {
                out.push_str("{{");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Names of placeholders in `text` that `vars` does not define, unique, in order of appearance.
pub fn unresolved(text: &str, vars: &Vars) -> Vec<String> {
    let mut names: Vec<String> = vec![];
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        match after.find("}}") {
            Some(end) => {
                let name = after[..end].trim();
                if !name.is_empty() && !vars.contains_key(name) && !names.iter().any(|n| n == name) {
                    names.push(name.to_string());
                }
                rest = &after[end + 2..];
            }
            None => break,
        }
    }
    names
}

/// Each `{{name}}` in `text`, with its byte range (braces included) and whether `vars` defines it.
pub fn placeholders(text: &str, vars: &Vars) -> Vec<(std::ops::Range<usize>, bool)> {
    let mut out = vec![];
    let mut pos = 0;
    while let Some(rel) = text[pos..].find("{{") {
        let start = pos + rel;
        let name_start = start + 2;
        let Some(end_rel) = text[name_start..].find("}}") else { break };
        let end = name_start + end_rel + 2;
        let name = text[name_start..end - 2].trim();
        if !name.is_empty() {
            out.push((start..end, vars.contains_key(name)));
        }
        pos = end;
    }
    out
}

/// Every text field that gets substituted when a request is sent.
pub fn map_fields(req: &mut Request, mut f: impl FnMut(&mut String)) {
    f(&mut req.url);
    for kv in req.params.iter_mut().chain(req.headers.iter_mut()) {
        f(&mut kv.key);
        f(&mut kv.value);
    }
    match &mut req.auth {
        Auth::Bearer { token } => f(token),
        Auth::Basic { username, password } => {
            f(username);
            f(password);
        }
        Auth::ApiKey { key, value, .. } => {
            f(key);
            f(value);
        }
        Auth::Inherit | Auth::None => {}
    }
    match &mut req.body {
        Body::None => {}
        Body::Raw { text, .. } => f(text),
        Body::Urlencoded { fields } => {
            for kv in fields {
                f(&mut kv.key);
                f(&mut kv.value);
            }
        }
        Body::FormData { fields } => {
            for field in fields {
                f(&mut field.value);
            }
        }
        Body::Binary { path } => f(path),
    }
}

/// A copy of `req` with every field substituted.
pub fn resolve_request(req: &Request, vars: &Vars) -> Request {
    let mut out = req.clone();
    map_fields(&mut out, |s| *s = substitute(s, vars));
    out
}

/// Unresolved placeholder names anywhere in the request, unique, in order.
pub fn unresolved_in_request(req: &Request, vars: &Vars) -> Vec<String> {
    let mut out = req.clone();
    let mut names: Vec<String> = vec![];
    map_fields(&mut out, |s| {
        for name in unresolved(s, vars) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    });
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, &str)]) -> Vars {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn environment_overrides_collection() {
        let col = [KeyValue::new("baseUrl", "a")];
        let env = Environment {
            name: "Staging".into(),
            variables: vec![EnvVar { name: "baseUrl".into(), value: "b".into(), secret: false }],
        };
        let v = build_vars(&col, Some(&env), &[]);
        assert_eq!(substitute("{{baseUrl}}", &v), "b");
    }

    #[test]
    fn folders_override_environment_and_nearest_folder_wins() {
        let env = Environment {
            name: "Staging".into(),
            variables: vec![
                EnvVar { name: "baseUrl".into(), value: "b".into(), secret: false },
                EnvVar { name: "limit".into(), value: "5".into(), secret: false },
            ],
        };
        // Nearest folder (Charges) first, then its parent (Payments).
        let folders = [vec![KeyValue::new("baseUrl", "c"), KeyValue::new("limit", "20")], vec![KeyValue::new("limit", "50")]];
        let v = build_vars(&[], Some(&env), &folders);
        assert_eq!(substitute("{{baseUrl}} {{limit}}", &v), "c 20");
    }

    #[test]
    fn disabled_folder_variable_falls_through_to_environment() {
        let env = Environment { name: "Staging".into(), variables: vec![EnvVar { name: "baseUrl".into(), value: "b".into(), secret: false }] };
        let folders = [vec![KeyValue { key: "baseUrl".into(), value: "c".into(), enabled: false }]];
        assert_eq!(substitute("{{baseUrl}}", &build_vars(&[], Some(&env), &folders)), "b");
    }

    #[test]
    fn disabled_collection_vars_and_empty_secrets_are_skipped() {
        let col = [KeyValue { key: "x".into(), value: "1".into(), enabled: false }];
        let env = Environment {
            name: "Dev".into(),
            variables: vec![EnvVar { name: "token".into(), value: String::new(), secret: true }],
        };
        let v = build_vars(&col, Some(&env), &[]);
        assert_eq!(unresolved("{{x}} {{token}}", &v), ["x", "token"]);
    }

    #[test]
    fn no_recursive_substitution() {
        let v = vars(&[("a", "{{b}}"), ("b", "B")]);
        assert_eq!(substitute("{{a}}", &v), "{{b}}");
    }

    #[test]
    fn inner_whitespace_is_ignored() {
        let v = vars(&[("a", "1")]);
        assert_eq!(substitute("{{ a }}", &v), "1");
    }

    #[test]
    fn unknown_and_malformed_stay_unchanged() {
        let v = vars(&[("a", "1")]);
        assert_eq!(substitute("{{unknown}}", &v), "{{unknown}}");
        assert_eq!(substitute("x {{ y", &v), "x {{ y");
        assert_eq!(substitute("{{}}", &v), "{{}}");
    }

    #[test]
    fn unresolved_names_are_unique_and_ordered() {
        let v = vars(&[("a", "1")]);
        assert_eq!(unresolved("{{z}} {{a}} {{ y }} {{z}}", &v), ["z", "y"]);
    }

    #[test]
    fn every_request_field_is_resolved() {
        let v = vars(&[("h", "example.com"), ("tok", "t1"), ("u", "me"), ("p", "pw"), ("k", "key1"), ("f", "/x")]);
        let mut req = Request::new("R");
        req.url = "https://{{h}}".into();
        req.params = vec![KeyValue::new("{{k}}", "{{h}}")];
        req.headers = vec![KeyValue::new("X", "{{tok}}")];
        req.auth = Auth::Basic { username: "{{u}}".into(), password: "{{p}}".into() };
        req.body = Body::Binary { path: "{{f}}/a.png".into() };
        let out = resolve_request(&req, &v);
        assert_eq!(out.url, "https://example.com");
        assert_eq!(out.params[0], KeyValue::new("key1", "example.com"));
        assert_eq!(out.headers[0].value, "t1");
        assert_eq!(out.auth, Auth::Basic { username: "me".into(), password: "pw".into() });
        assert_eq!(out.body, Body::Binary { path: "/x/a.png".into() });
        assert!(unresolved_in_request(&req, &vars(&[])).contains(&"h".to_string()));
    }

    #[test]
    fn placeholders_mark_defined_and_missing_names() {
        let v = vars(&[("host", "x")]);
        let text = "{{host}}/{{ missing }}/{{}}/{{host";
        let found = placeholders(text, &v);
        assert_eq!(found.len(), 2, "an empty name and an unclosed brace are skipped");
        assert_eq!(&text[found[0].0.clone()], "{{host}}");
        assert!(found[0].1);
        assert_eq!(&text[found[1].0.clone()], "{{ missing }}");
        assert!(!found[1].1);
    }
}

//! Literal secrets: detect them before Sync commits, and move them into environment secrets on import.

use crate::model::{Auth, CollectionMeta, EnvVar, Environment, FolderMeta, KeyValue, Request};
use crate::store::{COLLECTION_META, FOLDER_META};
use std::fs;
use std::path::Path;

/// A non-empty value with no `{{` in it. Variable references are not literal.
pub fn is_literal(value: &str) -> bool {
    !value.is_empty() && !value.contains("{{")
}

fn is_secret_header(name: &str) -> bool {
    ["authorization", "cookie", "x-api-key"].iter().any(|h| name.eq_ignore_ascii_case(h))
}

/// A literal secret found in a file that Sync is about to commit.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub file: String,
    pub field: String,
}

fn auth_fields(auth: &Auth) -> Vec<&'static str> {
    match auth {
        Auth::Bearer { token } if is_literal(token) => vec!["auth.token"],
        Auth::Basic { password, .. } if is_literal(password) => vec!["auth.password"],
        Auth::ApiKey { value, .. } if is_literal(value) => vec!["auth.value"],
        _ => vec![],
    }
}

fn request_fields(req: &Request) -> Vec<String> {
    let mut fields: Vec<String> = auth_fields(&req.auth).into_iter().map(String::from).collect();
    for h in req.headers.iter().filter(|h| is_secret_header(&h.key) && is_literal(&h.value)) {
        fields.push(format!("header {}", h.key));
    }
    fields
}

/// Scan only the changed files (repo-relative, `/` separators). Unreadable files are skipped.
pub fn scan_files(root: &Path, changed: &[String]) -> Vec<Hit> {
    let mut hits = vec![];
    for rel in changed {
        let name = rel.rsplit('/').next().unwrap_or(rel);
        let is_meta = name == COLLECTION_META || name == FOLDER_META;
        if rel.starts_with("environments/") || (!is_meta && (name.starts_with('_') || !name.ends_with(".toml"))) {
            continue;
        }
        let Ok(text) = fs::read_to_string(root.join(rel)) else { continue };
        let fields = if name == COLLECTION_META {
            CollectionMeta::from_toml(&text).map(|m| auth_fields(&m.auth).into_iter().map(String::from).collect()).unwrap_or_default()
        } else if name == FOLDER_META {
            FolderMeta::from_toml(&text).map(|m| auth_fields(&m.auth).into_iter().map(String::from).collect()).unwrap_or_default()
        } else if name.ends_with(".toml") {
            Request::from_toml(&text).map(|r| request_fields(&r)).unwrap_or_default()
        } else {
            continue;
        };
        hits.extend(fields.into_iter().map(|field| Hit { file: rel.clone(), field }));
    }
    hits
}

/// A literal moved into an environment secret: the field it came from, and the variable it became.
#[derive(Debug, Clone, PartialEq)]
pub struct Moved {
    pub field: String,
    pub name: String,
}

/// The first free name: `base`, then `base2`, `base3`, ...
fn fresh_name(env: &Environment, base: &str) -> String {
    let taken = |n: &str| env.variables.iter().any(|v| v.name == n);
    if !taken(base) {
        return base.to_string();
    }
    (2..).map(|i| format!("{base}{i}")).find(|n| !taken(n)).expect("unbounded range")
}

/// Add `value` as a new secret in `env` and return its variable name.
fn move_to_env(env: &mut Environment, base: &str, value: &str) -> String {
    let name = fresh_name(env, base);
    env.variables.push(EnvVar { name: name.clone(), value: value.into(), secret: true });
    name
}

fn secret_header_name(name: &str) -> Option<&'static str> {
    match name.to_ascii_lowercase().as_str() {
        "authorization" => Some("authorization"),
        "cookie" => Some("cookie"),
        "x-api-key" => Some("apiKey"),
        _ => None,
    }
}

/// Move literal auth secrets into `env` and replace them with `{{name}}`.
pub fn extract_from_auth(auth: &mut Auth, env: &mut Environment) -> Vec<Moved> {
    let mut moved = vec![];
    let mut take = |field: &str, value: &mut String, base: &str, env: &mut Environment| {
        if is_literal(value) {
            let name = move_to_env(env, base, value);
            *value = format!("{{{{{name}}}}}");
            moved.push(Moved { field: field.into(), name });
        }
    };
    match auth {
        Auth::Bearer { token } => take("auth.token", token, "token", env),
        Auth::Basic { password, .. } => take("auth.password", password, "password", env),
        Auth::ApiKey { value, .. } => take("auth.value", value, "apiKey", env),
        Auth::Inherit | Auth::None => {}
    }
    moved
}

/// Move literal auth and secret headers of a request into `env`.
pub fn extract_from_request(req: &mut Request, env: &mut Environment) -> Vec<Moved> {
    let mut moved = extract_from_auth(&mut req.auth, env);
    for KeyValue { key, value, .. } in req.headers.iter_mut() {
        let Some(base) = secret_header_name(key) else { continue };
        if is_literal(value) {
            let name = move_to_env(env, base, value);
            *value = format!("{{{{{name}}}}}");
            moved.push(Moved { field: format!("header {key}"), name });
        }
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_detection() {
        assert!(is_literal("sk_1"));
        assert!(!is_literal("{{token}}"));
        assert!(!is_literal(""));
        assert!(!is_literal("Bearer {{t}}"));
    }

    #[test]
    fn scan_reports_only_changed_literal_fields() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("api")).unwrap();
        let mut req = Request::new("Get");
        req.auth = Auth::Bearer { token: "abc".into() };
        req.headers = vec![
            KeyValue::new("X-API-Key", "k"),
            KeyValue::new("Accept", "json"),
        ];
        fs::write(root.join("api/get.toml"), req.to_toml().unwrap()).unwrap();
        let folder = FolderMeta {
            name: "Admin".into(),
            auth: Auth::Basic { username: "u".into(), password: "pw".into() },
            variables: vec![],
            order: vec![],
        };
        fs::write(root.join("api/_folder.toml"), folder.to_toml().unwrap()).unwrap();
        fs::write(root.join("api/other.toml"), Request::new("x").to_toml().unwrap()).unwrap();

        let changed = vec!["api/get.toml".to_string(), "api/_folder.toml".to_string()];
        let hits = scan_files(root, &changed);
        let fields: Vec<&str> = hits.iter().map(|h| h.field.as_str()).collect();
        assert_eq!(fields, ["auth.token", "header X-API-Key", "auth.password"]);

        let unchanged = scan_files(root, &["api/other.toml".to_string()]);
        assert!(unchanged.is_empty());
    }

    #[test]
    fn literal_bearer_moves_to_next_free_name() {
        let mut env = Environment {
            name: "default".into(),
            variables: vec![EnvVar { name: "token".into(), value: "old".into(), secret: true }],
        };
        let mut req = Request::new("Ping");
        req.auth = Auth::Bearer { token: "abc".into() };
        let moved = extract_from_request(&mut req, &mut env);
        assert_eq!(req.auth, Auth::Bearer { token: "{{token2}}".into() });
        assert_eq!(moved, [Moved { field: "auth.token".into(), name: "token2".into() }]);
        let secret = env.variables.iter().find(|v| v.name == "token2").unwrap();
        assert_eq!((secret.value.as_str(), secret.secret), ("abc", true));
    }
}

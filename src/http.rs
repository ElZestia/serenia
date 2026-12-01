//! Build an outgoing request from a stored request (`prepare`), send it (`send`), and format responses for display.

use crate::auth::{apply_auth, effective_auth};
use crate::model::{Auth, Body, FormKind, KeyValue, Request};
use crate::vars::{Vars, resolve_request};
use anyhow::{Context, Result, anyhow};
use reqwest::Url;
use reqwest::blocking::{Client, multipart};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const TIMEOUT: Duration = Duration::from_secs(30);
/// Text bodies longer than this are truncated for display.
pub const DISPLAY_LIMIT: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum FormPart {
    Text { name: String, value: String, content_type: Option<String> },
    File { name: String, path: PathBuf, filename: String, content_type: String },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Payload {
    None,
    /// Raw text or urlencoded fields. The Content-Type header is already set.
    Text(String),
    /// One file sent as the whole body, streamed from disk.
    Binary(PathBuf),
    Multipart(Vec<FormPart>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Prepared {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub payload: Payload,
}

#[derive(Debug, Clone)]
pub struct Response {
    pub status: u16,
    pub reason: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub elapsed: Duration,
}

/// A stored file path: repo-relative (`/` separators) inside the repo, absolute outside it.
pub fn store_file_path(repo_root: &Path, chosen: &Path) -> String {
    let root = repo_root.canonicalize().unwrap_or_else(|_| repo_root.to_path_buf());
    let file = chosen.canonicalize().unwrap_or_else(|_| chosen.to_path_buf());
    match file.strip_prefix(&root) {
        Ok(rel) => rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"),
        Err(_) => chosen.to_string_lossy().into_owned(),
    }
}

pub fn resolve_file_path(repo_root: &Path, stored: &str) -> PathBuf {
    let path = Path::new(stored);
    if path.is_absolute() { path.to_path_buf() } else { repo_root.join(stored) }
}

fn check_file(repo_root: &Path, stored: &str) -> Result<PathBuf> {
    let path = resolve_file_path(repo_root, stored);
    if !path.is_file() {
        return Err(anyhow!("File not found: {stored}"));
    }
    Ok(path)
}

fn set_content_type(headers: &mut Vec<(String, String)>, content_type: &str) {
    if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("content-type")) {
        headers.push(("Content-Type".into(), content_type.into()));
    }
}

fn guess_mime(path: &Path) -> String {
    mime_guess::from_path(path).first_or_octet_stream().essence_str().to_string()
}

/// Form-encode pairs the way browsers do (`two words` → `two+words`).
fn encode_pairs(pairs: &[(String, String)]) -> String {
    let mut url = Url::parse("http://localhost/").expect("constant URL");
    url.query_pairs_mut().extend_pairs(pairs.iter().map(|(k, v)| (k, v)));
    url.query().unwrap_or_default().to_string()
}

fn enabled_pairs(items: &[crate::model::KeyValue]) -> Vec<(String, String)> {
    items.iter().filter(|kv| kv.enabled).map(|kv| (kv.key.clone(), kv.value.clone())).collect()
}

/// Move a `?query` out of the URL and onto the end of `params`. Stored requests keep the query in params,
/// so one left in the URL would be sent twice.
pub fn move_query_to_params(req: &mut Request) {
    let Some((base, query)) = req.url.split_once('?') else { return };
    let mut url = Url::parse("http://localhost/").expect("constant URL");
    url.set_query(Some(query));
    req.params.extend(url.query_pairs().map(|(k, v)| KeyValue::new(&k, &v)));
    req.url = base.to_string();
}

/// The URL as it will be sent, before variables are filled in. Enabled params go on raw, so `{{placeholders}}` stay readable.
pub fn display_url(url: &str, params: &[KeyValue]) -> String {
    let query: Vec<String> = params.iter().filter(|kv| kv.enabled).map(|kv| format!("{}={}", kv.key, kv.value)).collect();
    if query.is_empty() {
        return url.to_string();
    }
    let sep = if url.contains('?') { '&' } else { '?' };
    format!("{url}{sep}{}", query.join("&"))
}

/// Substitute variables, apply auth and check files. Fails before anything is sent.
pub fn prepare(req: &Request, vars: &Vars, ancestors: &[(String, Auth)], repo_root: &Path) -> Result<Prepared> {
    let mut with_auth = req.clone();
    with_auth.auth = effective_auth(&req.auth, ancestors);
    let r = resolve_request(&with_auth, vars);

    let mut headers = enabled_pairs(&r.headers);
    let mut query = enabled_pairs(&r.params);
    apply_auth(&r.auth, &mut headers, &mut query);

    let payload = match &r.body {
        Body::None => Payload::None,
        Body::Raw { content_type, text } => {
            set_content_type(&mut headers, content_type);
            Payload::Text(text.clone())
        }
        Body::Urlencoded { fields } => {
            set_content_type(&mut headers, "application/x-www-form-urlencoded");
            Payload::Text(encode_pairs(&enabled_pairs(fields)))
        }
        Body::FormData { fields } => {
            let mut parts = vec![];
            for field in fields.iter().filter(|f| f.enabled) {
                match field.kind {
                    FormKind::Text => parts.push(FormPart::Text {
                        name: field.key.clone(),
                        value: field.value.clone(),
                        content_type: field.content_type.clone(),
                    }),
                    FormKind::File => {
                        let path = check_file(repo_root, &field.value)?;
                        let filename = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let content_type = field.content_type.clone().unwrap_or_else(|| guess_mime(&path));
                        parts.push(FormPart::File { name: field.key.clone(), path, filename, content_type });
                    }
                }
            }
            Payload::Multipart(parts)
        }
        Body::Binary { path } => {
            let path = check_file(repo_root, path)?;
            set_content_type(&mut headers, &guess_mime(&path));
            Payload::Binary(path)
        }
    };

    let mut url = r.url.clone();
    if !query.is_empty() {
        let sep = if url.contains('?') { '&' } else { '?' };
        url = format!("{url}{sep}{}", encode_pairs(&query));
    }
    Ok(Prepared { method: r.method.clone(), url, headers, payload })
}

/// Single-quote for a POSIX shell. Windows cmd.exe does not understand this quoting.
fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// A curl command that sends `p`, with variables already filled in (so secrets are included).
pub fn to_curl(p: &Prepared) -> String {
    let mut args = vec![format!("curl {}", sh_quote(&p.url))];
    if !p.method.eq_ignore_ascii_case("GET") {
        args.push(format!("-X {}", p.method));
    }
    for (k, v) in &p.headers {
        args.push(format!("-H {}", sh_quote(&format!("{k}: {v}"))));
    }
    match &p.payload {
        Payload::None => {}
        Payload::Text(t) => args.push(format!("--data-raw {}", sh_quote(t))),
        Payload::Binary(path) => args.push(format!("--data-binary {}", sh_quote(&format!("@{}", path.display())))),
        Payload::Multipart(parts) => {
            for part in parts {
                args.push(match part {
                    FormPart::Text { name, value, content_type: None } => format!("--form-string {}", sh_quote(&format!("{name}={value}"))),
                    FormPart::Text { name, value, content_type: Some(ct) } => format!("-F {}", sh_quote(&format!("{name}={value};type={ct}"))),
                    FormPart::File { name, path, filename, content_type } => {
                        format!("-F {}", sh_quote(&format!("{name}=@{};filename={filename};type={content_type}", path.display())))
                    }
                });
            }
        }
    }
    args.join(" \\\n  ")
}

fn build_form(parts: &[FormPart]) -> Result<multipart::Form> {
    let mut form = multipart::Form::new();
    for part in parts {
        match part {
            FormPart::Text { name, value, content_type } => {
                let mut p = multipart::Part::text(value.clone());
                if let Some(ct) = content_type {
                    p = p.mime_str(ct)?;
                }
                form = form.part(name.clone(), p);
            }
            FormPart::File { name, path, filename, content_type } => {
                let p = multipart::Part::file(path)
                    .with_context(|| format!("reading {}", path.display()))?
                    .file_name(filename.clone())
                    .mime_str(content_type)?;
                form = form.part(name.clone(), p);
            }
        }
    }
    Ok(form)
}

/// Blocking send with a 30 s timeout. Files are streamed from disk.
pub fn send(p: &Prepared) -> Result<Response> {
    let client = Client::builder().timeout(TIMEOUT).build()?;
    let method = reqwest::Method::from_bytes(p.method.as_bytes())?;
    let mut builder = client.request(method, &p.url);
    for (k, v) in &p.headers {
        builder = builder.header(k.as_str(), v.as_str());
    }
    builder = match &p.payload {
        Payload::None => builder,
        Payload::Text(text) => builder.body(text.clone()),
        Payload::Binary(path) => builder.body(File::open(path).with_context(|| format!("opening {}", path.display()))?),
        Payload::Multipart(parts) => builder.multipart(build_form(parts)?),
    };
    let started = Instant::now();
    let resp = builder.send()?;
    let status = resp.status();
    let headers = resp
        .headers()
        .iter()
        .map(|(k, v)| (k.to_string(), String::from_utf8_lossy(v.as_bytes()).into_owned()))
        .collect();
    let body = resp.bytes()?.to_vec();
    Ok(Response {
        status: status.as_u16(),
        reason: status.canonical_reason().unwrap_or("").to_string(),
        headers,
        body,
        elapsed: started.elapsed(),
    })
}

/// Text for the Body view: pretty JSON, UTF-8 text (truncated past 2 MB), or a binary summary.
pub fn display_body(bytes: &[u8]) -> String {
    if bytes.len() <= DISPLAY_LIMIT
        && let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes)
            && let Ok(pretty) = serde_json::to_string_pretty(&value) {
                return pretty;
            }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return format!("Binary response, {} bytes", bytes.len());
    };
    if text.len() <= DISPLAY_LIMIT {
        return text.to_string();
    }
    let mut end = DISPLAY_LIMIT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n… truncated ({} bytes total)", &text[..end], bytes.len())
}

/// `3174` → `3.1 KB`.
pub fn human_size(bytes: usize) -> String {
    const KB: f64 = 1024.0;
    let n = bytes as f64;
    if n < KB {
        format!("{bytes} B")
    } else if n < KB * KB {
        format!("{:.1} KB", n / KB)
    } else if n < KB * KB * KB {
        format!("{:.1} MB", n / (KB * KB))
    } else {
        format!("{:.1} GB", n / (KB * KB * KB))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{KeyValue, Request};

    #[test]
    fn missing_file_fails_before_sending() {
        let dir = tempfile::tempdir().unwrap();
        let mut req = Request::new("Upload");
        req.method = "POST".into();
        req.url = "https://x".into();
        req.body = Body::Binary { path: "uploads/nope.png".into() };
        let err = prepare(&req, &Vars::new(), &[], dir.path()).unwrap_err();
        assert_eq!(err.to_string(), "File not found: uploads/nope.png");
    }

    #[test]
    fn relative_and_absolute_stored_paths() {
        let dir = tempfile::tempdir().unwrap();
        let inside = dir.path().join("uploads");
        std::fs::create_dir_all(&inside).unwrap();
        let file = inside.join("a.png");
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(store_file_path(dir.path(), &file), "uploads/a.png");
        assert_eq!(resolve_file_path(dir.path(), "uploads/a.png"), dir.path().join("uploads/a.png"));

        let outside = tempfile::tempdir().unwrap();
        let other = outside.path().join("b.png");
        std::fs::write(&other, b"x").unwrap();
        assert_eq!(store_file_path(dir.path(), &other), other.to_string_lossy());
        assert_eq!(resolve_file_path(dir.path(), &other.to_string_lossy()), other);
    }

    #[test]
    fn enabled_params_are_appended_and_disabled_skipped() {
        let mut req = Request::new("Q");
        req.url = "https://x/items?a=1".into();
        req.params = vec![
            KeyValue::new("b", "2"),
            KeyValue { key: "c".into(), value: "3".into(), enabled: false },
        ];
        let p = prepare(&req, &Vars::new(), &[], Path::new(".")).unwrap();
        assert_eq!(p.url, "https://x/items?a=1&b=2");
    }

    #[test]
    fn url_query_moves_into_params_and_shows_back_in_the_url() {
        let mut req = Request::new("Q");
        req.url = "https://x/detail?id=01M8&region=D&name=two%20words&flag".into();
        req.params = vec![KeyValue::new("asd", "asd")];
        move_query_to_params(&mut req);
        assert_eq!(req.url, "https://x/detail");
        assert_eq!(
            req.params,
            [
                KeyValue::new("asd", "asd"),
                KeyValue::new("id", "01M8"),
                KeyValue::new("region", "D"),
                KeyValue::new("name", "two words"),
                KeyValue::new("flag", ""),
            ]
        );
        assert_eq!(display_url(&req.url, &req.params), "https://x/detail?asd=asd&id=01M8&region=D&name=two words&flag=");

        let p = prepare(&req, &Vars::new(), &[], Path::new(".")).unwrap();
        assert_eq!(p.url, "https://x/detail?asd=asd&id=01M8&region=D&name=two+words&flag=");
    }

    #[test]
    fn url_without_query_or_with_placeholders_is_left_alone() {
        let mut req = Request::new("Q");
        req.url = "{{baseUrl}}/items".into();
        move_query_to_params(&mut req);
        assert_eq!(req.url, "{{baseUrl}}/items");
        assert!(req.params.is_empty());

        req.url = "{{baseUrl}}/items?limit={{limit}}".into();
        move_query_to_params(&mut req);
        assert_eq!(req.params, [KeyValue::new("limit", "{{limit}}")]);
        assert_eq!(display_url(&req.url, &req.params), "{{baseUrl}}/items?limit={{limit}}");
    }

    #[test]
    fn to_curl_quotes_and_covers_payloads() {
        let mut p = Prepared {
            method: "POST".into(),
            url: "http://x/a?b=1&c=2".into(),
            headers: vec![("X-Note".into(), "it's".into())],
            payload: Payload::Text("{\"a\":\"it's\"}".into()),
        };
        assert_eq!(
            to_curl(&p),
            "curl 'http://x/a?b=1&c=2' \\\n  -X POST \\\n  -H 'X-Note: it'\\''s' \\\n  --data-raw '{\"a\":\"it'\\''s\"}'"
        );
        p.method = "GET".into();
        p.payload = Payload::Multipart(vec![FormPart::Text { name: "n".into(), value: "v".into(), content_type: None }]);
        assert!(to_curl(&p).ends_with("--form-string 'n=v'") && !to_curl(&p).contains("-X"));
    }

    #[test]
    fn display_body_formats() {
        assert_eq!(display_body(br#"{"a":1}"#), "{\n  \"a\": 1\n}");
        assert_eq!(display_body(&[0xff, 0xfe, 0x00]), "Binary response, 3 bytes");
        let big = "a".repeat(3 * 1024 * 1024);
        assert!(display_body(big.as_bytes()).ends_with("… truncated (3145728 bytes total)"));
        assert_eq!(human_size(3174), "3.1 KB");
    }
}

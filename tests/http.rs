//! Sends real requests to a local echo server.

use serenia::http::{prepare, send, Response};
use serenia::model::{Auth, Body, FormField, FormKind, KeyValue, Request};
use serenia::vars::{build_vars, Vars};
use std::path::Path;

/// Serves one request and answers with JSON describing what it received.
fn echo_server() -> String {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let base = format!("http://{}", server.server_addr().to_ip().unwrap());
    std::thread::spawn(move || {
        if let Ok(mut req) = server.recv() {
            let mut body = Vec::new();
            req.as_reader().read_to_end(&mut body).unwrap();
            let headers: Vec<[String; 2]> = req
                .headers()
                .iter()
                .map(|h| [h.field.as_str().to_string(), h.value.as_str().to_string()])
                .collect();
            let echo = serde_json::json!({
                "method": req.method().as_str(),
                "target": req.url(),
                "headers": headers,
                "body_len": body.len(),
                "body": String::from_utf8_lossy(&body),
            });
            let header: tiny_http::Header = "Content-Type: application/json".parse().unwrap();
            req.respond(tiny_http::Response::from_string(echo.to_string()).with_header(header)).unwrap();
        }
    });
    base
}

fn run(req: &Request, vars: &Vars, root: &Path) -> (Response, serde_json::Value) {
    let prepared = prepare(req, vars, &[], root).unwrap();
    let resp = send(&prepared).unwrap();
    let echo = serde_json::from_slice(&resp.body).unwrap();
    (resp, echo)
}

fn header<'a>(echo: &'a serde_json::Value, name: &str) -> Option<&'a str> {
    echo["headers"]
        .as_array()?
        .iter()
        .find(|h| h[0].as_str().unwrap().eq_ignore_ascii_case(name))
        .and_then(|h| h[1].as_str())
}

#[test]
fn folder_variable_reaches_the_wire() {
    let base = echo_server();
    let folders = [vec![KeyValue::new("id", "7")]];
    let vars = build_vars(&[KeyValue::new("baseUrl", &base)], None, &folders);
    let mut req = Request::new("Get");
    req.url = "{{baseUrl}}/items/{{id}}".into();
    let (resp, echo) = run(&req, &vars, Path::new("."));
    assert_eq!(resp.status, 200);
    assert_eq!(echo["target"], "/items/7");
}

#[test]
fn raw_json_with_variables_and_bearer() {
    let base = echo_server();
    let vars = build_vars(&[KeyValue::new("baseUrl", &base), KeyValue::new("id", "7")], None, &[]);
    let mut req = Request::new("Create");
    req.method = "POST".into();
    req.url = "{{baseUrl}}/items".into();
    req.auth = Auth::Bearer { token: "abc".into() };
    req.body = Body::Raw { content_type: "application/json".into(), text: "{\"id\":\"{{id}}\"}".into() };
    let (resp, echo) = run(&req, &vars, Path::new("."));
    assert_eq!(resp.status, 200);
    assert_eq!(echo["method"], "POST");
    assert_eq!(echo["target"], "/items");
    assert_eq!(header(&echo, "Authorization"), Some("Bearer abc"));
    assert_eq!(header(&echo, "Content-Type"), Some("application/json"));
    assert_eq!(echo["body"], "{\"id\":\"7\"}");
}

#[test]
fn urlencoded_body() {
    let base = echo_server();
    let mut req = Request::new("Form");
    req.method = "POST".into();
    req.url = base;
    req.body = Body::Urlencoded { fields: vec![KeyValue::new("a", "1"), KeyValue::new("b", "two words")] };
    let (_, echo) = run(&req, &Vars::new(), Path::new("."));
    assert_eq!(echo["body"], "a=1&b=two+words");
    assert_eq!(header(&echo, "Content-Type"), Some("application/x-www-form-urlencoded"));
}

#[test]
fn multipart_with_file_and_text() {
    let base = echo_server();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.txt");
    std::fs::write(&file, "file-contents").unwrap();
    let mut req = Request::new("Upload");
    req.method = "POST".into();
    req.url = base;
    req.body = Body::FormData {
        fields: vec![
            FormField {
                key: "avatar".into(),
                value: file.to_string_lossy().into_owned(),
                kind: FormKind::File,
                content_type: None,
                enabled: true,
            },
            FormField {
                key: "caption".into(),
                value: "hi".into(),
                kind: FormKind::Text,
                content_type: None,
                enabled: true,
            },
        ],
    };
    let (_, echo) = run(&req, &Vars::new(), dir.path());
    let body = echo["body"].as_str().unwrap();
    assert!(body.contains("filename=\"a.txt\""), "{body}");
    assert!(body.contains("file-contents"), "{body}");
    assert!(body.contains("name=\"caption\""), "{body}");
    assert!(body.contains("hi"), "{body}");
    assert!(header(&echo, "Content-Type").unwrap().starts_with("multipart/form-data"));
}

#[test]
fn binary_png_gets_image_content_type() {
    let base = echo_server();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("photo.png");
    let bytes: Vec<u8> = (0..200u8).collect();
    std::fs::write(&file, &bytes).unwrap();
    let mut req = Request::new("Put image");
    req.method = "PUT".into();
    req.url = base;
    req.body = Body::Binary { path: file.to_string_lossy().into_owned() };
    let (_, echo) = run(&req, &Vars::new(), dir.path());
    assert_eq!(header(&echo, "Content-Type"), Some("image/png"));
    assert_eq!(echo["body_len"], bytes.len());
}

#[test]
fn enabled_and_disabled_params_in_query() {
    let base = echo_server();
    let mut req = Request::new("Query");
    req.url = format!("{base}/q");
    req.params = vec![
        KeyValue::new("x", "1"),
        KeyValue { key: "z".into(), value: "3".into(), enabled: false },
        KeyValue::new("y", "2"),
    ];
    let (_, echo) = run(&req, &Vars::new(), Path::new("."));
    assert_eq!(echo["target"], "/q?x=1&y=2");
}

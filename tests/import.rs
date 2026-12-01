//! Postman and OpenAPI importers, end to end on the fixtures.

use serenia::import::{ImportedItem, openapi, postman};
use serenia::model::{ApiKeyIn, Auth, Body, FormKind, KeyValue};

const POSTMAN: &str = include_str!("fixtures/postman_v21.json");
const POSTMAN_ENV: &str = include_str!("fixtures/postman_env.json");
const PETSTORE: &str = include_str!("fixtures/openapi_petstore.yaml");
const MIN: &str = include_str!("fixtures/openapi_min.json");

fn request<'a>(items: &'a [ImportedItem], name: &str) -> &'a serenia::model::Request {
    items
        .iter()
        .find_map(|i| match i {
            ImportedItem::Request(r) if r.name == name => Some(r),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no request {name}"))
}

fn folder<'a>(items: &'a [ImportedItem], name: &str) -> &'a serenia::import::ImportedFolder {
    items
        .iter()
        .find_map(|i| match i {
            ImportedItem::Folder(f) if f.name == name => Some(f),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no folder {name}"))
}

#[test]
fn postman_keeps_structure_variables_and_auth() {
    let r = postman::import_collection(POSTMAN).unwrap();
    let col = &r.collection;
    assert_eq!(col.name, "Payments");
    assert_eq!(col.variables, [KeyValue::new("baseUrl", "https://api.pay.test")]);
    assert_eq!(col.auth, Auth::Bearer { token: "{{token}}".into() });

    let users = folder(&col.items, "Users");
    let admin = folder(&users.items, "Admin");
    let list = request(&admin.items, "List admins");
    assert_eq!(list.url, "{{baseUrl}}/admins");
    assert_eq!(list.params, [KeyValue::new("page", "1")]);
    assert_eq!(list.method, "GET");

    let charge = request(&col.items, "Create charge");
    assert_eq!(charge.headers, [KeyValue { key: "X-Debug".into(), value: "1".into(), enabled: false }]);
    assert_eq!(charge.body, Body::Raw { content_type: "application/json".into(), text: "{\n  \"amount\": 100\n}".into() });

    let login = request(&col.items, "Login");
    assert_eq!(login.body, Body::Urlencoded {
        fields: vec![KeyValue::new("user", "me"), KeyValue { key: "pw".into(), value: "x".into(), enabled: false }],
    });

    let upload = request(&col.items, "Upload receipt");
    let Body::FormData { fields } = &upload.body else { panic!("expected form-data") };
    assert_eq!(fields[0].kind, FormKind::File);
    assert_eq!(fields[0].value, "/tmp/a.png");
    assert_eq!(fields[1].value, "x");
}

#[test]
fn postman_reports_dropped_script_and_keeps_api_key() {
    let r = postman::import_collection(POSTMAN).unwrap();
    assert!(r.summary.contains(&"Dropped pre-request script in \"Create charge\"".to_string()), "{:?}", r.summary);
    let search = request(&r.collection.items, "Search");
    assert_eq!(search.auth, Auth::ApiKey { key: "X-Key".into(), value: "k123".into(), location: ApiKeyIn::Header });
}

#[test]
fn postman_environment_secret_is_marked() {
    let env = postman::import_environment(POSTMAN_ENV).unwrap();
    assert_eq!(env.name, "Staging");
    let token = env.variables.iter().find(|v| v.name == "token").unwrap();
    assert!(token.secret);
    let base = env.variables.iter().find(|v| v.name == "baseUrl").unwrap();
    assert!(!base.secret);
}

#[test]
fn openapi_tags_paths_and_names() {
    let r = openapi::import(PETSTORE).unwrap();
    let col = &r.collection;
    assert_eq!(col.name, "Petstore");
    assert_eq!(col.auth, Auth::Bearer { token: "{{token}}".into() });
    assert_eq!(col.variables, [KeyValue::new("baseUrl", "https://petstore.test/v1")]);

    let pets = folder(&col.items, "pets");
    let get_pet = request(&pets.items, "Get pet");
    assert_eq!(get_pet.url, "{{baseUrl}}/pets/{{petId}}");
    assert_eq!(get_pet.method, "GET");

    let store = folder(&col.items, "store");
    assert_eq!(request(&store.items, "getInventory").method, "GET");
    assert!(col.items.iter().any(|i| matches!(i, ImportedItem::Request(r) if r.name == "GET /health")));
}

#[test]
fn openapi_params_and_bodies() {
    let r = openapi::import(PETSTORE).unwrap();
    let pets = folder(&r.collection.items, "pets");

    let list = request(&pets.items, "List pets");
    assert_eq!(list.params, [KeyValue { key: "limit".into(), value: "20".into(), enabled: false }]);
    assert_eq!(list.body, Body::None);

    let create = request(&pets.items, "Create pet");
    assert_eq!(create.method, "POST");
    let Body::Raw { content_type, text } = &create.body else { panic!("expected raw body") };
    assert_eq!(content_type, "application/json");
    let example: serde_json::Value = serde_json::from_str(text).unwrap();
    assert_eq!(example, serde_json::json!({"name": "Rex", "tag": "dog"}));
    assert!(text.contains('\n'), "pretty-printed: {text}");

    let store = folder(&r.collection.items, "store");
    let orders = request(&store.items, "POST /orders");
    assert_eq!(orders.body, Body::Raw { content_type: "application/json".into(), text: "{}".into() });
}

#[test]
fn openapi_samples_bodies_params_and_headers_from_schemas() {
    let spec = r##"{"openapi":"3.0.0","info":{"title":"T"},"paths":{"/u/{id}":{"post":{
      "parameters":[
        {"name":"q","in":"query","required":true,"schema":{"type":"integer"}},
        {"name":"sort","in":"query","schema":{"type":"string","enum":["asc","desc"]}},
        {"name":"X-Trace","in":"header","required":true,"schema":{"type":"string","format":"uuid"}}],
      "requestBody":{"content":{"application/json":{"schema":{"$ref":"#/components/schemas/User"}}}}}}},
      "components":{"schemas":{"Address":{"type":"object","properties":{"zip":{"type":"string"}}},
        "User":{"type":"object","properties":{"name":{"type":"string"},"age":{"type":"integer"},"tags":{"type":"array","items":{"type":"string"}},"home":{"$ref":"#/components/schemas/Address"}}}}}}"##;
    let r = openapi::import(spec).unwrap();
    let ImportedItem::Request(req) = &r.collection.items[0] else { panic!("request") };
    assert_eq!(req.params, [KeyValue { key: "q".into(), value: "0".into(), enabled: true }, KeyValue { key: "sort".into(), value: "asc".into(), enabled: false }]);
    assert_eq!(req.headers, [KeyValue { key: "X-Trace".into(), value: "00000000-0000-0000-0000-000000000000".into(), enabled: true }]);
    let Body::Raw { text, .. } = &req.body else { panic!("raw body") };
    let v: serde_json::Value = serde_json::from_str(text).unwrap();
    assert_eq!(v, serde_json::json!({"name":"string","age":0,"tags":["string"],"home":{"zip":"string"}}));
}

#[test]
fn openapi_without_servers_warns() {
    let r = openapi::import(MIN).unwrap();
    assert_eq!(r.collection.variables, [KeyValue::new("baseUrl", "")]);
    assert_eq!(r.summary, ["No servers in spec; set {{baseUrl}}"]);
}

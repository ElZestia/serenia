//! Data types stored as TOML. Field names and tags are the on-disk format.

use anyhow::Result;
use serde::{de::DeserializeOwned, Deserialize, Serialize};

fn yes() -> bool {
    true
}

fn auth_none() -> Auth {
    Auth::None
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeyValue {
    pub key: String,
    pub value: String,
    #[serde(default = "yes")]
    pub enabled: bool,
}

impl KeyValue {
    pub fn new(key: &str, value: &str) -> Self {
        Self { key: key.into(), value: value.into(), enabled: true }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ApiKeyIn {
    Header,
    Query,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Auth {
    #[default]
    Inherit,
    None,
    Bearer {
        token: String,
    },
    Basic {
        username: String,
        password: String,
    },
    ApiKey {
        key: String,
        value: String,
        #[serde(rename = "in")]
        location: ApiKeyIn,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FormKind {
    #[default]
    Text,
    File,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FormField {
    pub key: String,
    /// Text value, or the file path for `File` rows.
    pub value: String,
    #[serde(default)]
    pub kind: FormKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    #[serde(default = "yes")]
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Body {
    #[default]
    None,
    Raw {
        content_type: String,
        text: String,
    },
    Urlencoded {
        fields: Vec<KeyValue>,
    },
    FormData {
        fields: Vec<FormField>,
    },
    Binary {
        path: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub name: String,
    #[serde(default = "default_method")]
    pub method: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub params: Vec<KeyValue>,
    #[serde(default)]
    pub headers: Vec<KeyValue>,
    #[serde(default)]
    pub auth: Auth,
    #[serde(default)]
    pub body: Body,
}

fn default_method() -> String {
    "GET".into()
}

impl Request {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.into(),
            method: default_method(),
            url: String::new(),
            params: vec![],
            headers: vec![],
            auth: Auth::Inherit,
            body: Body::None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FolderMeta {
    pub name: String,
    #[serde(default)]
    pub auth: Auth,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variables: Vec<KeyValue>,
    #[serde(default)]
    pub order: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CollectionMeta {
    pub name: String,
    #[serde(default = "auth_none")]
    pub auth: Auth,
    #[serde(default)]
    pub variables: Vec<KeyValue>,
    #[serde(default)]
    pub order: Vec<String>,
}

/// One environment variable. The value of a secret variable lives only in `<env>.secret.toml`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct EnvVar {
    pub name: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub secret: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Environment {
    pub name: String,
    #[serde(default)]
    pub variables: Vec<EnvVar>,
}

fn parse<T: DeserializeOwned>(text: &str) -> Result<T> {
    Ok(toml::from_str(text)?)
}

fn write<T: Serialize>(value: &T) -> Result<String> {
    Ok(toml::to_string_pretty(value)?)
}

impl Request {
    pub fn to_toml(&self) -> Result<String> {
        write(self)
    }
    pub fn from_toml(text: &str) -> Result<Self> {
        parse(text)
    }
}

impl FolderMeta {
    pub fn to_toml(&self) -> Result<String> {
        write(self)
    }
    pub fn from_toml(text: &str) -> Result<Self> {
        parse(text)
    }
}

impl CollectionMeta {
    pub fn to_toml(&self) -> Result<String> {
        write(self)
    }
    pub fn from_toml(text: &str) -> Result<Self> {
        parse(text)
    }
}

impl Environment {
    pub fn to_toml(&self) -> Result<String> {
        write(self)
    }
    pub fn from_toml(text: &str) -> Result<Self> {
        parse(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_request_round_trips() {
        let mut r = Request::new("Create charge");
        r.method = "POST".into();
        r.url = "{{baseUrl}}/charges".into();
        r.params = vec![KeyValue::new("limit", "20")];
        r.headers = vec![KeyValue { key: "X-Debug".into(), value: "1".into(), enabled: false }];
        r.auth = Auth::ApiKey { key: "k".into(), value: "{{apiKey}}".into(), location: ApiKeyIn::Query };
        r.body = Body::Raw {
            content_type: "application/json".into(),
            text: "{\n  \"a\": 1,\n  \"b\": 2\n}".into(),
        };
        let text = r.to_toml().unwrap();
        assert!(text.contains("\"\"\""), "multi-line body should be written as \"\"\": {text}");
        assert_eq!(Request::from_toml(&text).unwrap(), r);
    }

    #[test]
    fn form_and_binary_bodies_round_trip() {
        let mut r = Request::new("Upload");
        r.method = "POST".into();
        r.body = Body::FormData {
            fields: vec![
                FormField {
                    key: "avatar".into(),
                    value: "uploads/a.png".into(),
                    kind: FormKind::File,
                    content_type: Some("image/png".into()),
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
        let text = r.to_toml().unwrap();
        assert_eq!(Request::from_toml(&text).unwrap(), r);

        r.body = Body::Binary { path: "/tmp/f.bin".into() };
        let text = r.to_toml().unwrap();
        assert_eq!(Request::from_toml(&text).unwrap(), r);
    }

    #[test]
    fn minimal_file_gets_defaults() {
        let r = Request::from_toml("name = \"Ping\"\n").unwrap();
        assert_eq!(r.auth, Auth::Inherit);
        assert_eq!(r.body, Body::None);
        assert!(r.headers.is_empty());
        assert_eq!(r.method, "GET");
    }

    #[test]
    fn collection_defaults_to_no_auth() {
        let c = CollectionMeta::from_toml("name = \"Payments\"\n").unwrap();
        assert_eq!(c.auth, Auth::None);
        assert!(c.variables.is_empty());
    }
}

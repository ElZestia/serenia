//! Importers produce an in-memory collection. `finish` moves literal secrets; `write_collection` stores it.

pub mod curl;
pub mod openapi;
pub mod postman;

use crate::model::{CollectionMeta, Environment, FolderMeta, KeyValue, Request, Auth};
use crate::secrets::{extract_from_auth, extract_from_request};
use crate::store;
use anyhow::{Result, bail};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub enum ImportedItem {
    Folder(ImportedFolder),
    Request(Request),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportedFolder {
    pub name: String,
    pub auth: Auth,
    pub items: Vec<ImportedItem>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportedCollection {
    pub name: String,
    pub auth: Auth,
    pub variables: Vec<KeyValue>,
    pub items: Vec<ImportedItem>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportResult {
    pub collection: ImportedCollection,
    pub summary: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    PostmanCollection,
    PostmanEnvironment,
    OpenApi,
    Curl,
    Unknown,
}

/// Recognize pasted or picked text. JSON and YAML are both accepted.
pub fn detect(text: &str) -> Kind {
    if let Some(rest) = text.trim_start().strip_prefix("curl")
        && (rest.is_empty() || rest.starts_with(char::is_whitespace)) {
            return Kind::Curl;
        }
    let parsed: Option<serde_json::Value> = serde_json::from_str(text).ok().or_else(|| serde_yaml_ng::from_str(text).ok());
    let Some(v) = parsed.filter(|v| v.is_object()) else { return Kind::Unknown };
    if v.get("openapi").is_some() {
        Kind::OpenApi
    } else if v.get("info").is_some() && v.get("item").is_some() {
        Kind::PostmanCollection
    } else if v.get("values").is_some_and(|x| x.is_array()) && v.get("info").is_none() {
        Kind::PostmanEnvironment
    } else {
        Kind::Unknown
    }
}

/// Move every literal secret in the collection into `env` and note each move in the summary.
pub fn finish(result: &mut ImportResult, env: &mut Environment) {
    let mut moved = extract_from_auth(&mut result.collection.auth, env);
    fn walk(items: &mut [ImportedItem], env: &mut Environment, moved: &mut Vec<crate::secrets::Moved>) {
        for item in items {
            match item {
                ImportedItem::Folder(f) => {
                    moved.extend(extract_from_auth(&mut f.auth, env));
                    walk(&mut f.items, env, moved);
                }
                ImportedItem::Request(r) => moved.extend(extract_from_request(r, env)),
            }
        }
    }
    walk(&mut result.collection.items, env, &mut moved);
    result.summary.extend(moved_lines(&moved));
}

/// Summary lines for secrets moved into an environment.
pub fn moved_lines(moved: &[crate::secrets::Moved]) -> Vec<String> {
    moved.iter().map(|m| format!("Moved {} to {{{{{}}}}}", m.field, m.name)).collect()
}

/// What a pasted or picked text turns into. Nothing is written yet.
#[derive(Debug, Clone, PartialEq)]
pub enum Imported {
    Collection(ImportResult),
    Environment(Environment),
    Request(Request),
}

/// Run the importer that matches `text`.
pub fn import_text(text: &str) -> Result<Imported> {
    Ok(match detect(text) {
        Kind::PostmanCollection => Imported::Collection(postman::import_collection(text)?),
        Kind::PostmanEnvironment => Imported::Environment(postman::import_environment(text)?),
        Kind::OpenApi => Imported::Collection(openapi::import(text)?),
        Kind::Curl => Imported::Request(curl::parse(text)?),
        Kind::Unknown => bail!("Not a curl command, Postman collection or environment, or OpenAPI spec"),
    })
}

/// Create the collection (with its auth and variables) and every folder and request under `root`.
pub fn write_collection(root: &Path, collection: &ImportedCollection) -> Result<PathBuf> {
    let dir = store::create_collection(root, &collection.name)?;
    let meta = CollectionMeta {
        name: collection.name.clone(),
        auth: collection.auth.clone(),
        variables: collection.variables.clone(),
        order: vec![],
    };
    store::write_atomic(&dir.join(store::COLLECTION_META), &meta.to_toml()?)?;
    write_items(&dir, &collection.items)?;
    Ok(dir)
}

fn write_items(parent: &Path, items: &[ImportedItem]) -> Result<()> {
    for item in items {
        match item {
            ImportedItem::Folder(f) => {
                let dir = store::create_folder(parent, &f.name)?;
                let meta = FolderMeta { name: f.name.clone(), auth: f.auth.clone(), variables: vec![], order: vec![] };
                store::write_atomic(&dir.join(store::FOLDER_META), &meta.to_toml()?)?;
                write_items(&dir, &f.items)?;
            }
            ImportedItem::Request(r) => {
                let path = store::create_request(parent, &r.name)?;
                store::save_request(&path, r)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::EnvVar;

    const POSTMAN: &str = include_str!("../../tests/fixtures/postman_v21.json");
    const POSTMAN_ENV: &str = include_str!("../../tests/fixtures/postman_env.json");
    const PETSTORE: &str = include_str!("../../tests/fixtures/openapi_petstore.yaml");
    const MIN: &str = include_str!("../../tests/fixtures/openapi_min.json");

    #[test]
    fn detect_recognizes_each_format() {
        assert_eq!(detect(POSTMAN), Kind::PostmanCollection);
        assert_eq!(detect(POSTMAN_ENV), Kind::PostmanEnvironment);
        assert_eq!(detect(PETSTORE), Kind::OpenApi);
        assert_eq!(detect(MIN), Kind::OpenApi);
        assert_eq!(detect("curl https://x"), Kind::Curl);
        assert_eq!(detect("hello"), Kind::Unknown);
    }

    #[test]
    fn import_text_runs_the_matching_importer() {
        assert!(matches!(import_text(POSTMAN).unwrap(), Imported::Collection(_)));
        assert!(matches!(import_text(POSTMAN_ENV).unwrap(), Imported::Environment(_)));
        assert!(matches!(import_text(MIN).unwrap(), Imported::Collection(_)));
        assert!(matches!(import_text("curl https://x").unwrap(), Imported::Request(_)));
        assert!(import_text("hello").unwrap_err().to_string().starts_with("Not a curl command"));
    }

    #[test]
    fn written_collection_loads_back_with_same_names_and_order() {
        let dir = tempfile::tempdir().unwrap();
        let mut result = postman::import_collection(POSTMAN).unwrap();
        let mut env = Environment { name: "default".into(), variables: vec![] };
        finish(&mut result, &mut env);
        let col_dir = write_collection(dir.path(), &result.collection).unwrap();
        assert!(col_dir.join(store::COLLECTION_META).is_file());

        let loaded = store::load_project(dir.path()).unwrap();
        let names = |nodes: &[store::Node]| nodes.iter().map(store::Node::name).collect::<Vec<_>>();
        let root = &loaded.collections[0];
        assert_eq!(root.name, "Payments");
        assert_eq!(names(&root.children), names_of(&result.collection.items));
    }

    fn names_of(items: &[ImportedItem]) -> Vec<String> {
        items
            .iter()
            .map(|i| match i {
                ImportedItem::Folder(f) => f.name.clone(),
                ImportedItem::Request(r) => r.name.clone(),
            })
            .collect()
    }

    #[test]
    fn finish_moves_literal_api_key_to_variable() {
        let mut result = postman::import_collection(POSTMAN).unwrap();
        let mut env = Environment { name: "default".into(), variables: vec![] };
        finish(&mut result, &mut env);
        let search = result
            .collection
            .items
            .iter()
            .find_map(|i| match i {
                ImportedItem::Request(r) if r.name == "Search" => Some(r),
                _ => None,
            })
            .unwrap();
        assert_eq!(search.auth, Auth::ApiKey {
            key: "X-Key".into(),
            value: "{{apiKey}}".into(),
            location: crate::model::ApiKeyIn::Header,
        });
        assert!(env.variables.contains(&EnvVar { name: "apiKey".into(), value: "k123".into(), secret: true }));
        assert!(result.summary.iter().any(|l| l.contains("{{apiKey}}")));
    }
}

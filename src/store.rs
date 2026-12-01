//! Project files on disk: collections, folders, requests and environments.

use crate::model::{Auth, CollectionMeta, Environment, EnvVar, FolderMeta, KeyValue, Request};
use anyhow::{Context, Result};
use std::fs;
use std::path::{Path, PathBuf};

pub const COLLECTION_META: &str = "_collection.toml";
pub const FOLDER_META: &str = "_folder.toml";
pub const ENV_DIR: &str = "environments";

const RESERVED: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9",
    "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9", ENV_DIR,
];

/// Lowercase ASCII-safe name for files and directories. Never empty, never a reserved name.
pub fn slugify(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let s: String = out.trim_matches('-').chars().take(80).collect();
    let s = s.trim_matches('-');
    if s.is_empty() {
        return "item".into();
    }
    if RESERVED.contains(&s) {
        return format!("{s}-1");
    }
    s.to_string()
}

/// A path in `dir` for `name` (plus `ext`) that does not exist yet: `get.toml`, `get-2.toml`, ...
pub fn unique_path(dir: &Path, name: &str, ext: &str) -> PathBuf {
    let base = slugify(name);
    let mut n = 1;
    loop {
        let stem = if n == 1 { base.clone() } else { format!("{base}-{n}") };
        let p = dir.join(format!("{stem}{ext}"));
        if !p.exists() {
            return p;
        }
        n += 1;
    }
}

/// Write via a temp file and rename, so a crash leaves the old or the new contents.
pub fn write_atomic(path: &Path, contents: &str) -> Result<()> {
    let dir = path.parent().context("path has no parent directory")?;
    fs::create_dir_all(dir)?;
    let file = path.file_name().context("path has no file name")?.to_string_lossy();
    let tmp = dir.join(format!(".{file}.{}.tmp", std::process::id()));
    fs::write(&tmp, contents).with_context(|| format!("writing {}", tmp.display()))?;
    fs::rename(&tmp, path).with_context(|| format!("saving {}", path.display()))?;
    Ok(())
}

/// The slug of an item: directory name, or request file name without `.toml`.
pub fn slug_of(path: &Path) -> String {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    name.strip_suffix(".toml").map(str::to_string).unwrap_or(name)
}

#[derive(Debug, Clone)]
pub struct RequestItem {
    pub path: PathBuf,
    pub request: Request,
}

#[derive(Debug, Clone)]
pub struct Folder {
    pub name: String,
    pub path: PathBuf,
    pub auth: Auth,
    pub variables: Vec<KeyValue>,
    pub children: Vec<Node>,
}

#[derive(Debug, Clone)]
pub enum Node {
    Folder(Folder),
    Request(RequestItem),
    /// A file or folder that could not be parsed; the rest of the project still loads.
    Broken { path: PathBuf, error: String },
}

impl Node {
    pub fn name(&self) -> String {
        match self {
            Node::Folder(f) => f.name.clone(),
            Node::Request(r) => r.request.name.clone(),
            Node::Broken { path, .. } => slug_of(path),
        }
    }

    pub fn path(&self) -> &Path {
        match self {
            Node::Folder(f) => &f.path,
            Node::Request(r) => &r.path,
            Node::Broken { path, .. } => path,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Collection {
    pub name: String,
    pub path: PathBuf,
    pub auth: Auth,
    pub variables: Vec<KeyValue>,
    pub children: Vec<Node>,
    /// Set when `_collection.toml` could not be parsed.
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Project {
    pub root: PathBuf,
    pub collections: Vec<Collection>,
    pub environments: Vec<String>,
}

fn is_hidden(name: &str) -> bool {
    name.starts_with('.')
}

fn sort_children(mut nodes: Vec<(String, Node)>, order: &[String]) -> Vec<Node> {
    nodes.sort_by(|(sa, na), (sb, nb)| match (order.iter().position(|o| o == sa), order.iter().position(|o| o == sb)) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => na.name().to_lowercase().cmp(&nb.name().to_lowercase()).then_with(|| sa.cmp(sb)),
    });
    nodes.into_iter().map(|(_, n)| n).collect()
}

fn load_children(dir: &Path, order: &[String]) -> Vec<Node> {
    let Ok(entries) = fs::read_dir(dir) else { return vec![] };
    let mut nodes = vec![];
    for entry in entries.flatten() {
        let path = entry.path();
        let file_name = entry.file_name().to_string_lossy().into_owned();
        if is_hidden(&file_name) {
            continue;
        }
        if path.is_dir() {
            if !path.join(FOLDER_META).is_file() {
                continue;
            }
            let node = match load_folder(&path) {
                Ok(f) => Node::Folder(f),
                Err(e) => Node::Broken { path: path.clone(), error: format!("{e:#}") },
            };
            nodes.push((slug_of(&path), node));
        } else if file_name.ends_with(".toml") && !file_name.starts_with('_') {
            let node = match read_request(&path) {
                Ok(request) => Node::Request(RequestItem { path: path.clone(), request }),
                Err(e) => Node::Broken { path: path.clone(), error: format!("{e:#}") },
            };
            nodes.push((slug_of(&path), node));
        }
    }
    sort_children(nodes, order)
}

fn load_folder(dir: &Path) -> Result<Folder> {
    let meta = FolderMeta::from_toml(&fs::read_to_string(dir.join(FOLDER_META))?)?;
    Ok(Folder {
        name: meta.name,
        path: dir.to_path_buf(),
        auth: meta.auth,
        variables: meta.variables,
        children: load_children(dir, &meta.order),
    })
}

fn load_collection(dir: &Path) -> Collection {
    let loaded = fs::read_to_string(dir.join(COLLECTION_META))
        .map_err(anyhow::Error::from)
        .and_then(|t| CollectionMeta::from_toml(&t));
    match loaded {
        Ok(m) => Collection {
            name: m.name,
            path: dir.to_path_buf(),
            auth: m.auth,
            variables: m.variables,
            children: load_children(dir, &m.order),
            error: None,
        },
        Err(e) => Collection {
            name: slug_of(dir),
            path: dir.to_path_buf(),
            auth: Auth::None,
            variables: vec![],
            children: vec![],
            error: Some(format!("{e:#}")),
        },
    }
}

/// Read a project: collections are directories with `_collection.toml` in the root.
pub fn load_project(root: &Path) -> Result<Project> {
    let mut collections = vec![];
    for entry in fs::read_dir(root)?.flatten() {
        let path = entry.path();
        if is_hidden(&entry.file_name().to_string_lossy()) || !path.is_dir() {
            continue;
        }
        if path.join(COLLECTION_META).is_file() {
            collections.push(load_collection(&path));
        }
    }
    collections.sort_by_key(|c| c.name.to_lowercase());
    Ok(Project { root: root.to_path_buf(), collections, environments: list_environments(root) })
}

fn list_environments(root: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(root.join(ENV_DIR)) else { return vec![] };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().to_string_lossy().into_owned();
            if file.ends_with(".secret.toml") || !file.ends_with(".toml") {
                return None;
            }
            let text = fs::read_to_string(e.path()).ok()?;
            Some(Environment::from_toml(&text).map(|env| env.name).unwrap_or_else(|_| slug_of(&e.path())))
        })
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

/// Ancestor auth from the nearest folder up to the collection (last).
pub fn ancestors_auth(col: &Collection, path: &Path) -> Vec<(String, Auth)> {
    fn walk(nodes: &[Node], path: &Path, out: &mut Vec<(String, Auth)>) {
        for node in nodes {
            if let Node::Folder(f) = node
                && path.starts_with(&f.path)
            {
                walk(&f.children, path, out);
                out.push((f.name.clone(), f.auth.clone()));
            }
        }
    }
    let mut out = vec![];
    walk(&col.children, path, &mut out);
    out.push((col.name.clone(), col.auth.clone()));
    out
}

/// Folder variables from the nearest folder up to the outermost one. The collection's own variables are not included.
pub fn ancestors_vars(col: &Collection, path: &Path) -> Vec<Vec<KeyValue>> {
    fn walk(nodes: &[Node], path: &Path, out: &mut Vec<Vec<KeyValue>>) {
        for node in nodes {
            if let Node::Folder(f) = node
                && path.starts_with(&f.path)
            {
                walk(&f.children, path, out);
                out.push(f.variables.clone());
            }
        }
    }
    let mut out = vec![];
    walk(&col.children, path, &mut out);
    out
}

pub fn read_request(path: &Path) -> Result<Request> {
    Request::from_toml(&fs::read_to_string(path)?)
}

pub fn save_request(path: &Path, request: &Request) -> Result<()> {
    write_atomic(path, &request.to_toml()?)
}

/// Apply `f` to the order list of the folder or collection `dir`. The root has no metadata, so nothing happens.
fn with_order(dir: &Path, f: impl FnOnce(&mut Vec<String>)) -> Result<()> {
    let col = dir.join(COLLECTION_META);
    let folder = dir.join(FOLDER_META);
    if col.is_file() {
        let mut m = CollectionMeta::from_toml(&fs::read_to_string(&col)?)?;
        f(&mut m.order);
        write_atomic(&col, &m.to_toml()?)
    } else if folder.is_file() {
        let mut m = FolderMeta::from_toml(&fs::read_to_string(&folder)?)?;
        f(&mut m.order);
        write_atomic(&folder, &m.to_toml()?)
    } else {
        Ok(())
    }
}

/// What the settings page shows for a collection or folder.
pub struct ContainerMeta {
    pub name: String,
    pub auth: Auth,
    pub variables: Vec<KeyValue>,
    pub collection: bool,
}

pub fn read_container(dir: &Path) -> Result<ContainerMeta> {
    let col = dir.join(COLLECTION_META);
    if col.is_file() {
        let m = CollectionMeta::from_toml(&fs::read_to_string(&col)?)?;
        return Ok(ContainerMeta { name: m.name, auth: m.auth, variables: m.variables, collection: true });
    }
    let m = FolderMeta::from_toml(&fs::read_to_string(dir.join(FOLDER_META))?)?;
    Ok(ContainerMeta { name: m.name, auth: m.auth, variables: m.variables, collection: false })
}

/// Save a collection's or folder's auth and variables.
pub fn save_container(dir: &Path, auth: Auth, variables: Vec<KeyValue>) -> Result<()> {
    let col = dir.join(COLLECTION_META);
    if col.is_file() {
        let mut m = CollectionMeta::from_toml(&fs::read_to_string(&col)?)?;
        m.auth = auth;
        m.variables = variables;
        return write_atomic(&col, &m.to_toml()?);
    }
    let folder = dir.join(FOLDER_META);
    let mut m = FolderMeta::from_toml(&fs::read_to_string(&folder)?)?;
    m.auth = auth;
    m.variables = variables;
    write_atomic(&folder, &m.to_toml()?)
}

pub fn create_collection(root: &Path, name: &str) -> Result<PathBuf> {
    let dir = unique_path(root, name, "");
    fs::create_dir_all(&dir)?;
    let meta = CollectionMeta { name: name.into(), auth: Auth::None, variables: vec![], order: vec![] };
    write_atomic(&dir.join(COLLECTION_META), &meta.to_toml()?)?;
    Ok(dir)
}

pub fn create_folder(parent: &Path, name: &str) -> Result<PathBuf> {
    let dir = unique_path(parent, name, "");
    fs::create_dir_all(&dir)?;
    let meta = FolderMeta { name: name.into(), auth: Auth::Inherit, variables: vec![], order: vec![] };
    write_atomic(&dir.join(FOLDER_META), &meta.to_toml()?)?;
    let slug = slug_of(&dir);
    with_order(parent, |o| o.push(slug))?;
    Ok(dir)
}

pub fn create_request(dir: &Path, name: &str) -> Result<PathBuf> {
    let path = unique_path(dir, name, ".toml");
    save_request(&path, &Request::new(name))?;
    let slug = slug_of(&path);
    with_order(dir, |o| o.push(slug))?;
    Ok(path)
}

fn is_dir_node(path: &Path) -> bool {
    path.is_dir()
}

/// Rename a request, folder or collection. The file or directory moves, and its slot in the parent order is kept.
pub fn rename_node(path: &Path, new_name: &str) -> Result<PathBuf> {
    let parent = path.parent().context("item has no parent")?.to_path_buf();
    let old_slug = slug_of(path);
    let is_dir = is_dir_node(path);
    let target = if slugify(new_name) == old_slug {
        path.to_path_buf()
    } else {
        unique_path(&parent, new_name, if is_dir { "" } else { ".toml" })
    };
    if is_dir {
        set_meta_name(path, new_name)?;
    } else {
        let mut request = read_request(path)?;
        request.name = new_name.into();
        save_request(path, &request)?;
    }
    if target != path {
        fs::rename(path, &target).with_context(|| format!("renaming {}", path.display()))?;
        let new_slug = slug_of(&target);
        with_order(&parent, |o| {
            for entry in o.iter_mut().filter(|e| **e == old_slug) {
                *entry = new_slug.clone();
            }
        })?;
    }
    Ok(target)
}

fn set_meta_name(dir: &Path, name: &str) -> Result<()> {
    let col = dir.join(COLLECTION_META);
    if col.is_file() {
        let mut m = CollectionMeta::from_toml(&fs::read_to_string(&col)?)?;
        m.name = name.into();
        return write_atomic(&col, &m.to_toml()?);
    }
    let folder = dir.join(FOLDER_META);
    let mut m = FolderMeta::from_toml(&fs::read_to_string(&folder)?)?;
    m.name = name.into();
    write_atomic(&folder, &m.to_toml()?)
}

/// Delete a request file, or a folder or collection with everything under it.
pub fn delete_node(path: &Path) -> Result<()> {
    let parent = path.parent().context("item has no parent")?.to_path_buf();
    let slug = slug_of(path);
    if is_dir_node(path) {
        fs::remove_dir_all(path)?;
    } else {
        fs::remove_file(path)?;
    }
    with_order(&parent, |o| o.retain(|e| *e != slug))
}

/// Copy a request as "<name> copy" right after the original in its folder.
pub fn duplicate_request(path: &Path) -> Result<PathBuf> {
    let parent = path.parent().context("item has no parent")?.to_path_buf();
    let mut request = read_request(path)?;
    request.name = format!("{} copy", request.name);
    let copy = unique_path(&parent, &request.name, ".toml");
    save_request(&copy, &request)?;
    let (old, new) = (slug_of(path), slug_of(&copy));
    with_order(&parent, |o| match o.iter().position(|e| *e == old) {
        Some(i) => o.insert(i + 1, new),
        None => o.push(new),
    })?;
    Ok(copy)
}

fn ensure_line(path: &Path, line: &str) -> Result<()> {
    let text = fs::read_to_string(path).unwrap_or_default();
    if text.lines().any(|l| l.trim() == line) {
        return Ok(());
    }
    let mut out = text;
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(line);
    out.push('\n');
    write_atomic(path, &out)
}

/// Make sure the repository ignores secret files and keeps TOML line endings stable.
pub fn init_project_files(root: &Path) -> Result<()> {
    ensure_line(&root.join(".gitignore"), "*.secret.toml")?;
    ensure_line(&root.join(".gitattributes"), "*.toml text eol=lf")
}

fn env_files(root: &Path, name: &str) -> (PathBuf, PathBuf) {
    let stem = slugify(name);
    let dir = root.join(ENV_DIR);
    (dir.join(format!("{stem}.toml")), dir.join(format!("{stem}.secret.toml")))
}

/// Load an environment and fill its secret values from the git-ignored secret file.
pub fn load_environment(root: &Path, name: &str) -> Result<Environment> {
    let (plain, secret) = env_files(root, name);
    let mut env = Environment::from_toml(&fs::read_to_string(&plain)?)?;
    if secret.is_file() {
        let stored = Environment::from_toml(&fs::read_to_string(&secret)?)?;
        for var in env.variables.iter_mut().filter(|v| v.secret) {
            if let Some(s) = stored.variables.iter().find(|s| s.name == var.name) {
                var.value = s.value.clone();
            }
        }
    }
    Ok(env)
}

/// Save an environment: secret values go only to `<env>.secret.toml`.
pub fn save_environment(root: &Path, env: &Environment) -> Result<()> {
    let (plain, secret) = env_files(root, &env.name);
    let mut public = env.clone();
    for var in public.variables.iter_mut().filter(|v| v.secret) {
        var.value.clear();
    }
    write_atomic(&plain, &public.to_toml()?)?;
    let secrets: Vec<EnvVar> = env.variables.iter().filter(|v| v.secret && !v.value.is_empty()).cloned().collect();
    if secrets.is_empty() {
        if secret.is_file() {
            fs::remove_file(&secret)?;
        }
        return Ok(());
    }
    let stored = Environment { name: env.name.clone(), variables: secrets };
    write_atomic(&secret, &stored.to_toml()?)
}

/// Remove an environment's files, its secret file included. Missing files are fine.
pub fn delete_environment(root: &Path, name: &str) -> Result<()> {
    let (plain, secret) = env_files(root, name);
    for file in [plain, secret] {
        if file.is_file() {
            fs::remove_file(&file)?;
        }
    }
    Ok(())
}

/// Save an environment under its current name. If `old` names a different file, that file is removed after the save.
/// Refuses to overwrite another environment with the same file name.
pub fn save_environment_as(root: &Path, old: Option<&str>, env: &Environment) -> Result<()> {
    let same_file = old.is_some_and(|o| slugify(o) == slugify(&env.name));
    let (plain, _) = env_files(root, &env.name);
    if plain.exists() && !same_file {
        anyhow::bail!("An environment named {} already exists", env.name);
    }
    save_environment(root, env)?;
    if let Some(old) = old.filter(|_| !same_file) {
        delete_environment(root, old)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::KeyValue;

    fn tmp() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn container_auth_and_variables_round_trip() {
        let d = tmp();
        let col = create_collection(d.path(), "API").unwrap();
        let charges = create_folder(&col, "Charges").unwrap();
        let var = KeyValue { key: "baseUrl".into(), value: "https://api.dev".into(), enabled: true };
        save_container(&col, Auth::Bearer { token: "{{token}}".into() }, vec![var]).unwrap();
        let basic = Auth::Basic { username: "u".into(), password: "p".into() };
        save_container(&charges, basic.clone(), vec![KeyValue { key: "limit".into(), value: "20".into(), enabled: true }]).unwrap();

        let c = read_container(&col).unwrap();
        assert!(c.collection);
        assert_eq!(c.auth, Auth::Bearer { token: "{{token}}".into() });
        assert_eq!(c.variables[0].key, "baseUrl");
        let f = read_container(&charges).unwrap();
        assert!(!f.collection);
        assert_eq!(f.variables, vec![KeyValue { key: "limit".into(), value: "20".into(), enabled: true }]);
        assert_eq!(f.auth, basic);

        let project = load_project(d.path()).unwrap();
        let chain = ancestors_auth(&project.collections[0], &charges.join("get.toml"));
        assert_eq!(chain[0], ("Charges".to_string(), basic));
    }

    #[test]
    fn folder_file_without_variables_loads_and_saves_without_the_key() {
        let d = tmp();
        let col = create_collection(d.path(), "API").unwrap();
        let folder = create_folder(&col, "Charges").unwrap();
        let old = "name = \"Charges\"\n\n[auth]\ntype = \"bearer\"\ntoken = \"{{token}}\"\n";
        fs::write(folder.join(FOLDER_META), old).unwrap();

        let loaded = load_folder(&folder).unwrap();
        assert!(loaded.variables.is_empty());
        assert_eq!(loaded.auth, Auth::Bearer { token: "{{token}}".into() });

        let text = FolderMeta::from_toml(&fs::read_to_string(folder.join(FOLDER_META)).unwrap()).unwrap().to_toml().unwrap();
        assert!(!text.contains("variables"), "{text}");
    }

    #[test]
    fn environment_rename_and_delete() {
        let d = tmp();
        let mut env = Environment { name: "Dev".into(), variables: vec![EnvVar { name: "token".into(), value: "sk_1".into(), secret: true }] };
        save_environment_as(d.path(), None, &env).unwrap();

        // Same file name: a case-only rename keeps the files.
        env.name = "dev".into();
        save_environment_as(d.path(), Some("Dev"), &env).unwrap();
        assert!(d.path().join(ENV_DIR).join("dev.toml").is_file());

        // A different name moves the files and removes the old ones.
        env.name = "Staging".into();
        save_environment_as(d.path(), Some("dev"), &env).unwrap();
        assert!(!d.path().join(ENV_DIR).join("dev.toml").exists());
        assert!(!d.path().join(ENV_DIR).join("dev.secret.toml").exists());
        assert_eq!(load_environment(d.path(), "Staging").unwrap().variables[0].value, "sk_1");

        // Another environment with the same file name is refused and nothing is overwritten.
        let other = Environment { name: "staging".into(), variables: vec![] };
        assert!(save_environment_as(d.path(), None, &other).is_err());
        assert_eq!(load_environment(d.path(), "Staging").unwrap().variables.len(), 1);

        delete_environment(d.path(), "Staging").unwrap();
        assert!(!d.path().join(ENV_DIR).join("staging.toml").exists());
        assert!(!d.path().join(ENV_DIR).join("staging.secret.toml").exists());
    }

    #[test]
    fn slugify_is_safe_on_every_os() {
        assert_eq!(slugify("Users/Admin"), "users-admin");
        assert_eq!(slugify("a:b*c?"), "a-b-c");
        assert_eq!(slugify("CON"), "con-1");
        assert_eq!(slugify("trailing."), "trailing");
        assert_eq!(slugify("🚀"), "item");
        assert_eq!(slugify("environments"), "environments-1");
    }

    #[test]
    fn same_name_twice_gets_two_files() {
        let d = tmp();
        let a = create_request(d.path(), "Get").unwrap();
        let b = create_request(d.path(), "Get").unwrap();
        assert_ne!(a, b);
        assert!(a.exists() && b.exists());
    }

    #[test]
    fn nested_layout_and_stored_order() {
        let d = tmp();
        let col = create_collection(d.path(), "Payments API").unwrap();
        assert_eq!(col.file_name().unwrap(), "payments-api");
        let charges = create_folder(&col, "Charges").unwrap();
        let list = create_request(&charges, "List charges").unwrap();
        assert!(col.join(COLLECTION_META).is_file());
        assert!(charges.join(FOLDER_META).is_file());
        assert!(list.ends_with("charges/list-charges.toml"));
        let create = create_request(&charges, "Create charge").unwrap();
        let project = load_project(d.path()).unwrap();
        let names: Vec<String> = match &project.collections[0].children[0] {
            Node::Folder(f) => f.children.iter().map(Node::name).collect(),
            other => panic!("expected folder, got {other:?}"),
        };
        assert_eq!(names, ["List charges", "Create charge"]);
        assert!(create.exists());
    }

    #[test]
    fn unordered_items_append_alphabetically_and_broken_file_is_isolated() {
        let d = tmp();
        let col = create_collection(d.path(), "API").unwrap();
        create_request(&col, "Zebra").unwrap();
        fs::write(col.join("apple.toml"), "name = \"Apple\"\n").unwrap();
        fs::write(col.join("mango.toml"), "<<<<<<< HEAD\nname = \"x\"\n=======\n>>>>>>> other\n").unwrap();
        fs::write(col.join("README.md"), "# hi").unwrap();
        let project = load_project(d.path()).unwrap();
        let children = &project.collections[0].children;
        let names: Vec<String> = children.iter().map(Node::name).collect();
        assert_eq!(names.len(), 3, "README.md must be ignored: {names:?}");
        assert!(children.iter().any(|n| matches!(n, Node::Broken { .. })));
        assert!(children.iter().any(|n| matches!(n, Node::Request(r) if r.request.name == "Zebra")));
    }

    #[test]
    fn rename_keeps_slot_and_delete_removes_subtree() {
        let d = tmp();
        let col = create_collection(d.path(), "API").unwrap();
        let first = create_request(&col, "First").unwrap();
        let second = create_request(&col, "List charges").unwrap();
        let renamed = rename_node(&second, "All charges").unwrap();
        assert!(!second.exists() && renamed.exists());
        let names: Vec<String> = load_project(d.path()).unwrap().collections[0].children.iter().map(Node::name).collect();
        assert_eq!(names, ["First", "All charges"]);
        assert!(first.exists());

        let folder = create_folder(&col, "Gone").unwrap();
        create_request(&folder, "Inside").unwrap();
        delete_node(&folder).unwrap();
        assert!(!folder.exists());
        assert_eq!(load_project(d.path()).unwrap().collections[0].children.len(), 2);
    }

    #[test]
    fn duplicate_creates_copy_next_to_original() {
        let d = tmp();
        let col = create_collection(d.path(), "API").unwrap();
        let get = create_request(&col, "Get customer").unwrap();
        create_request(&col, "Other").unwrap();
        let copy = duplicate_request(&get).unwrap();
        assert_eq!(read_request(&copy).unwrap().name, "Get customer copy");
        let names: Vec<String> = load_project(d.path()).unwrap().collections[0].children.iter().map(Node::name).collect();
        assert_eq!(names, ["Get customer", "Get customer copy", "Other"]);
    }

    #[test]
    fn init_is_idempotent() {
        let d = tmp();
        init_project_files(d.path()).unwrap();
        init_project_files(d.path()).unwrap();
        let ignore = fs::read_to_string(d.path().join(".gitignore")).unwrap();
        assert_eq!(ignore.matches("*.secret.toml").count(), 1);
        let attrs = fs::read_to_string(d.path().join(".gitattributes")).unwrap();
        assert_eq!(attrs.matches("*.toml text eol=lf").count(), 1);
    }

    #[test]
    fn secret_goes_only_to_secret_file_and_loads_back() {
        let d = tmp();
        let env = Environment {
            name: "Dev".into(),
            variables: vec![
                EnvVar { name: "baseUrl".into(), value: "https://api.dev".into(), secret: false },
                EnvVar { name: "token".into(), value: "sk_live_1".into(), secret: true },
            ],
        };
        save_environment(d.path(), &env).unwrap();
        let plain = fs::read_to_string(d.path().join("environments/dev.toml")).unwrap();
        let secret = fs::read_to_string(d.path().join("environments/dev.secret.toml")).unwrap();
        assert!(!plain.contains("sk_live_1"));
        assert!(secret.contains("sk_live_1"));
        assert_eq!(load_environment(d.path(), "Dev").unwrap(), env);
    }

    #[test]
    fn ancestor_auth_is_nearest_first() {
        let d = tmp();
        let col_dir = create_collection(d.path(), "API").unwrap();
        let folder = create_folder(&col_dir, "Admin").unwrap();
        let inner = create_folder(&folder, "Deep").unwrap();
        let req = create_request(&inner, "Ping").unwrap();
        let mut meta = FolderMeta::from_toml(&fs::read_to_string(folder.join(FOLDER_META)).unwrap()).unwrap();
        meta.auth = Auth::Bearer { token: "{{t}}".into() };
        write_atomic(&folder.join(FOLDER_META), &meta.to_toml().unwrap()).unwrap();
        let project = load_project(d.path()).unwrap();
        let chain = ancestors_auth(&project.collections[0], &req);
        let names: Vec<&str> = chain.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["Deep", "Admin", "API"]);
        assert_eq!(chain[1].1, Auth::Bearer { token: "{{t}}".into() });
    }

    #[test]
    fn ancestor_variables_are_nearest_folder_first() {
        let d = tmp();
        let col_dir = create_collection(d.path(), "Payments API").unwrap();
        let payments = create_folder(&col_dir, "Payments").unwrap();
        let charges = create_folder(&payments, "Charges").unwrap();
        let req = create_request(&charges, "List").unwrap();
        let kv = |k: &str, v: &str| KeyValue::new(k, v);
        save_container(&payments, Auth::Inherit, vec![kv("limit", "50")]).unwrap();
        save_container(&charges, Auth::Inherit, vec![kv("limit", "20")]).unwrap();
        let project = load_project(d.path()).unwrap();
        assert_eq!(ancestors_vars(&project.collections[0], &req), vec![vec![kv("limit", "20")], vec![kv("limit", "50")]]);
    }

    #[test]
    fn collection_variables_load() {
        let d = tmp();
        let col = create_collection(d.path(), "API").unwrap();
        let mut meta = CollectionMeta::from_toml(&fs::read_to_string(col.join(COLLECTION_META)).unwrap()).unwrap();
        meta.variables = vec![KeyValue::new("baseUrl", "https://x")];
        write_atomic(&col.join(COLLECTION_META), &meta.to_toml().unwrap()).unwrap();
        assert_eq!(load_project(d.path()).unwrap().collections[0].variables[0].value, "https://x");
    }
}

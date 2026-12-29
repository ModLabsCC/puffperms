//! Users, groups and tracks as files that people can read and change.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::fs;
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::{Map, Value};

use super::document::{self, Style};
use super::page;
use crate::core::action::{Action, Filter};
use crate::core::holder::{Group, Track, User};
use crate::net::{Result, text};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Yaml,
    Json,
    Toml,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Yaml => ".yml",
            Self::Json => ".json",
            Self::Toml => ".toml",
        }
    }

    fn style(self) -> Style {
        match self {
            Self::Yaml => Style::Yaml,
            Self::Json | Self::Toml => Style::Plain,
        }
    }

    fn read(self, input: &str) -> Result<Value> {
        if input.trim().is_empty() {
            return Ok(Value::Object(Map::new()));
        }
        match self {
            Self::Yaml => serde_yaml_ng::from_str(input).map_err(text),
            Self::Json => serde_json::from_str(input).map_err(text),
            Self::Toml => toml::from_str(input).map_err(text),
        }
    }

    fn write(self, value: &Value) -> Result<String> {
        match self {
            Self::Yaml => serde_yaml_ng::to_string(value).map_err(text),
            Self::Json => Ok(serde_json::to_string_pretty(value).map_err(text)? + "\n"),
            Self::Toml => toml::to_string_pretty(value).map_err(text),
        }
    }
}

/// When a file was changed last, and how long it is
type Stamp = (Option<SystemTime>, u64);

pub struct FileStore {
    format: Format,
    /// One file for all users, one for all groups and one for all tracks
    combined: bool,
    name: String,
    /// The folder of the plugin
    root: PathBuf,
    names: RefCell<HashMap<String, String>>,
    seen: RefCell<HashMap<PathBuf, Stamp>>,
}

const USERS: &str = "users";
const GROUPS: &str = "groups";
const TRACKS: &str = "tracks";
const NAMES: &str = "uuidcache.txt";
const LOG: &str = "actions.json";

impl FileStore {
    /// Reads `yaml`, `json-combined` and the like
    pub fn new(method: &str, root: impl Into<PathBuf>) -> Option<Self> {
        let (format, combined) = match method.strip_suffix("-combined") {
            Some(format) => (format, true),
            None => (method, false),
        };
        let (format, label) = match format {
            "yaml" | "yml" => (Format::Yaml, "YAML"),
            "json" => (Format::Json, "JSON"),
            "toml" => (Format::Toml, "TOML"),
            _ => return None,
        };
        let store = Self {
            format,
            combined,
            name: format!("{label}{}", if combined { " Combined" } else { "" }),
            root: root.into(),
            names: RefCell::default(),
            seen: RefCell::default(),
        };
        store.read_names();
        store.changed_outside();
        Some(store)
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    fn folder(&self) -> PathBuf {
        self.root.join(match self.format {
            Format::Yaml => "yaml-storage",
            Format::Json => "json-storage",
            Format::Toml => "toml-storage",
        })
    }

    fn path(&self, kind: &str, name: &str) -> PathBuf {
        let extension = self.format.extension();
        if self.combined {
            self.folder().join(format!("{kind}{extension}"))
        } else {
            self.folder()
                .join(kind)
                .join(format!("{}{extension}", file_name(name)))
        }
    }

    fn read_file(&self, path: &Path) -> Result<Option<Value>> {
        let problem = |error: String| format!("{}: {error}", path.display());
        match fs::read_to_string(path) {
            Ok(content) => self.format.read(&content).map(Some).map_err(problem),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(problem(error.to_string())),
        }
    }

    /// Writes in one step, so that a crash leaves either the old or the new file
    fn write_file(&self, path: &Path, content: &[u8]) -> Result<()> {
        let result = (|| {
            if let Some(folder) = path.parent() {
                fs::create_dir_all(folder)?;
            }
            let new = path.with_extension("new");
            fs::write(&new, content)?;
            fs::rename(&new, path)
        })();
        result.map_err(|error| format!("{}: {error}", path.display()))?;
        self.remember(path);
        Ok(())
    }

    fn remember(&self, path: &Path) {
        let mut seen = self.seen.borrow_mut();
        match stamp(path) {
            Some(stamp) => seen.insert(path.to_owned(), stamp),
            None => seen.remove(path),
        };
    }

    fn load(&self, kind: &str, name: &str) -> Result<Option<Value>> {
        let document = self.read_file(&self.path(kind, name))?;
        Ok(if self.combined {
            document.and_then(|mut all| all.get_mut(name).map(Value::take))
        } else {
            document
        })
    }

    fn load_all(&self, kind: &str) -> Result<BTreeMap<String, Value>> {
        if self.combined {
            let all = self.read_file(&self.path(kind, ""))?;
            return Ok(match all {
                Some(Value::Object(all)) => all.into_iter().collect(),
                _ => BTreeMap::new(),
            });
        }
        let mut out = BTreeMap::new();
        for path in files_in(&self.folder().join(kind)) {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if let Some(name) = name.strip_suffix(self.format.extension())
                && let Some(document) = self.read_file(&path)?
            {
                out.insert(real_name(name), document);
            }
        }
        Ok(out)
    }

    /// Saves a document, or deletes it if there is none
    fn save(&self, kind: &str, name: &str, document: Option<Value>) -> Result<()> {
        let path = self.path(kind, name);
        if self.combined {
            let mut all = match self.read_file(&path)? {
                Some(Value::Object(all)) => all,
                _ => Map::new(),
            };
            match document {
                Some(document) => all.insert(name.to_owned(), document),
                None => all.shift_remove(name),
            };
            let all = Value::Object(all);
            return self.write_file(&path, self.format.write(&all)?.as_bytes());
        }
        let Some(document) = document else {
            return match fs::remove_file(&path) {
                Err(error) if error.kind() != ErrorKind::NotFound => {
                    Err(format!("{}: {error}", path.display()))
                }
                _ => {
                    self.remember(&path);
                    Ok(())
                }
            };
        };
        self.write_file(&path, self.format.write(&document)?.as_bytes())
    }

    /// Whether somebody changed a file by hand since the last time
    pub fn changed_outside(&self) -> bool {
        let extension = self.format.extension();
        let paths: Vec<PathBuf> = [USERS, GROUPS, TRACKS]
            .into_iter()
            .flat_map(|kind| {
                if self.combined {
                    vec![self.path(kind, "")]
                } else {
                    files_in(&self.folder().join(kind))
                }
            })
            .filter(|path| path.to_string_lossy().ends_with(extension))
            .collect();
        let now: HashMap<PathBuf, Stamp> = paths
            .into_iter()
            .filter_map(|path| stamp(&path).map(|stamp| (path, stamp)))
            .collect();
        let mut seen = self.seen.borrow_mut();
        let changed = *seen != now;
        *seen = now;
        changed
    }

    pub fn load_user(&self, id: &str) -> Result<Option<User>> {
        let document = self.load(USERS, id)?;
        Ok(document.map(|document| document::read_user(id, &document)))
    }

    pub fn save_user(&self, before: &User, after: &User) -> Result<()> {
        let mut user = after.clone();
        if let Some(current) = self.load_user(&after.id)? {
            let (removed, added) = before.nodes.changes_to(&after.nodes);
            user.nodes = current.nodes;
            user.nodes.apply(&removed, &added);
        }
        let document = (!user.is_default())
            .then(|| document::write_user(&user, self.format.style(), !self.combined));
        self.save(USERS, &user.id, document)
    }

    pub fn all_users(&self) -> Result<Vec<User>> {
        let users = self.load_all(USERS)?;
        Ok(users
            .iter()
            .map(|(id, document)| document::read_user(id, document))
            .filter(|user| !user.is_default())
            .collect())
    }

    pub fn load_groups(&self) -> Result<Vec<Group>> {
        let groups = self.load_all(GROUPS)?;
        Ok(groups
            .iter()
            .map(|(name, document)| document::read_group(name, document))
            .collect())
    }

    pub fn save_group(&self, before: &Group, after: &Group) -> Result<()> {
        let mut group = after.clone();
        if let Some(current) = self.load(GROUPS, &after.name)? {
            let (removed, added) = before.nodes.changes_to(&after.nodes);
            group.nodes = document::read_nodes(&current);
            group.nodes.apply(&removed, &added);
        }
        let document = document::write_group(&group, self.format.style(), !self.combined);
        self.save(GROUPS, &group.name, Some(document))
    }

    pub fn delete_group(&self, name: &str) -> Result<()> {
        self.save(GROUPS, name, None)
    }

    pub fn load_tracks(&self) -> Result<Vec<Track>> {
        let tracks = self.load_all(TRACKS)?;
        Ok(tracks
            .iter()
            .map(|(name, document)| document::read_track(name, document))
            .collect())
    }

    pub fn save_track(&self, track: &Track) -> Result<()> {
        let document = document::write_track(track, !self.combined);
        self.save(TRACKS, &track.name, Some(document))
    }

    pub fn delete_track(&self, name: &str) -> Result<()> {
        self.save(TRACKS, name, None)
    }

    fn read_names(&self) {
        let content = fs::read_to_string(self.root.join(NAMES)).unwrap_or_default();
        let mut names = self.names.borrow_mut();
        for line in content.lines().filter(|line| !line.starts_with('#')) {
            if let Some((id, name)) = line.split_once(':') {
                names.insert(id.to_owned(), name.to_owned());
            }
        }
    }

    fn write_names(&self) -> Result<()> {
        let mut out = "# UUID lookup cache of puffperms\n".to_owned();
        for (id, name) in self.names.borrow().iter() {
            let _ = writeln!(out, "{id}:{name}");
        }
        self.write_file(&self.root.join(NAMES), out.as_bytes())
    }

    pub fn save_player(&self, id: &str, name: &str) -> Result<()> {
        let mut names = self.names.borrow_mut();
        if names.get(id).is_some_and(|old| old == name) {
            return Ok(());
        }
        let before = names.len();
        // Somebody else has this name now
        names.retain(|_, other| !other.eq_ignore_ascii_case(name));
        let is_new = names.len() == before && !names.contains_key(id);
        names.insert(id.to_owned(), name.to_owned());
        drop(names);
        let path = self.root.join(NAMES);
        if is_new && path.exists() {
            let line = format!("{id}:{name}\n");
            return append(&path, &line);
        }
        self.write_names()
    }

    pub fn player_id(&self, name: &str) -> Result<Option<String>> {
        let names = self.names.borrow();
        let found = names
            .iter()
            .find(|(_, other)| other.eq_ignore_ascii_case(name));
        Ok(found.map(|(id, _)| id.clone()))
    }

    pub fn player_name(&self, id: &str) -> Result<Option<String>> {
        Ok(self.names.borrow().get(id).cloned())
    }

    pub fn delete_player(&self, id: &str) -> Result<()> {
        if self.names.borrow_mut().remove(id).is_some() {
            self.write_names()?;
        }
        Ok(())
    }

    pub fn log(&self, action: &Action) -> Result<()> {
        append(&self.root.join(LOG), &format!("{}\n", action.to_json()))
    }

    pub fn log_page(
        &self,
        filter: &Filter,
        offset: usize,
        limit: usize,
    ) -> Result<(Vec<Action>, usize)> {
        let content = match fs::read_to_string(self.root.join(LOG)) {
            Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
            content => content.map_err(text)?,
        };
        let actions = content
            .lines()
            .filter_map(|line| Action::from_json(&serde_json::from_str(line).ok()?))
            .collect();
        Ok(page(actions, filter, offset, limit))
    }

    pub fn ping(&self) -> Result<()> {
        Ok(())
    }
}

fn append(path: &Path, content: &str) -> Result<()> {
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut file| file.write_all(content.as_bytes()))
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn stamp(path: &Path) -> Option<Stamp> {
    let data = fs::metadata(path).ok()?;
    Some((data.modified().ok(), data.len()))
}

fn files_in(folder: &Path) -> Vec<PathBuf> {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect()
}

/// A name that is safe on every system. `../x` must not leave the folder
fn file_name(name: &str) -> String {
    let mut out = String::new();
    for (index, c) in name.char_indices() {
        let safe = !c.is_control()
            && !matches!(
                c,
                '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '%'
            )
            && !(c == '.' && index == 0);
        if safe {
            out.push(c);
        } else {
            let _ = write!(out, "%{:02x}", u32::from(c));
        }
    }
    out
}

fn real_name(file: &str) -> String {
    let mut out = String::new();
    let mut rest = file;
    while let Some((before, after)) = rest.split_once('%') {
        out.push_str(before);
        let code = after
            .get(..2)
            .and_then(|code| u8::from_str_radix(code, 16).ok());
        if let Some(code) = code {
            out.push(char::from(code));
            rest = &after[2..];
        } else {
            out.push('%');
            rest = after;
        }
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::super::Backend;
    use super::super::tests::{BOB, check, run};
    use super::*;
    use crate::core::holder::Holder;
    use crate::core::node::Node;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("puffperms-test-{name}"));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn every_format_keeps_everything() {
        for format in ["yaml", "json", "toml"] {
            for method in [format.to_owned(), format!("{format}-combined")] {
                let folder = folder(&method);
                let store = Backend::File(FileStore::new(&method, &folder).unwrap());
                run(check(&store));
                fs::remove_dir_all(folder).unwrap();
            }
        }
    }

    #[test]
    fn files_of_luckperms_can_be_read() {
        let folder = folder("import");
        let users = folder.join("yaml-storage/users");
        fs::create_dir_all(&users).unwrap();
        let path = users.join(format!("{BOB}.yml"));
        fs::write(
            &path,
            format!(
                "uuid: {BOB}\nname: Bob\nprimary-group: admin\npermissions:\n- a.b\n- c.d:\n    \
                 value: false\n    server: lobby\n    context:\n      world: [x, y]\nparents:\n\
                 - admin\n- vip:\n    expiry: 4000000000\nprefixes:\n- '&c[x]':\n    priority: 5\n\
                 meta:\n- homes:\n    value: 5\n"
            ),
        )
        .unwrap();
        let store = FileStore::new("yaml", &folder).unwrap();
        let user = store.load_user(BOB).unwrap().unwrap();
        assert_eq!(user.nodes.len(), 6);
        let lobby = user.nodes.iter().find(|node| node.key() == "c.d").unwrap();
        assert!(!lobby.value);
        assert_eq!(lobby.contexts.len(), 3);
        assert!(user.nodes.iter().any(|node| node.key() == "meta.homes.5"));

        assert!(!store.changed_outside());
        let mut changed = user.clone();
        changed.set_node(Node::new("mine"));
        store.save_user(&user, &changed).unwrap();
        assert!(!store.changed_outside());
        fs::write(&path, "name: Bob\npermissions: [other]\n").unwrap();
        assert!(store.changed_outside());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn names_of_groups_stay_in_the_folder() {
        assert_eq!(file_name("../../x"), "%2e.%2f..%2fx");
        for name in ["../../x", "a:b", "100%", "normal", "ä.b"] {
            assert_eq!(real_name(&file_name(name)), name);
        }
    }
}

//! Translations of the messages, which volunteers write for LuckPerms. They are not part of the
//! plugin, but files in the folder `translations`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use crate::app::App;
use crate::core::text::{parse_properties, set_languages};
use crate::core::time;
use crate::net::{Result, request, text};
use crate::web::{Web, is_code};

const LIMIT: Duration = Duration::from_secs(20);
const MAX_SIZE: usize = 1024 * 1024;
const MAX_LANGUAGES: usize = 100;
/// The files are looked for again after so many seconds
const KEEP: i64 = 23 * 60 * 60;

#[derive(Debug, PartialEq)]
pub struct Language {
    id: String,
    pub name: String,
    /// Such as `de_DE`
    pub locale: String,
    pub progress: u64,
    pub contributors: Vec<String>,
}

fn downloaded(folder: &Path) -> PathBuf {
    folder.join("translations").join("repository")
}

fn own(folder: &Path) -> PathBuf {
    folder.join("translations").join("custom")
}

fn files(folder: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let paths = entries.map(|entry| entry.path());
    paths
        .filter(|path| path.extension().is_some_and(|it| it == "properties"))
        .collect()
}

/// Reads all files. Own ones count more than those from the internet
pub fn reload(folder: &Path) {
    let mut out: HashMap<String, HashMap<String, String>> = HashMap::new();
    for path in [downloaded(folder), own(folder)]
        .iter()
        .flat_map(|it| files(it))
    {
        let Some(tag) = path.file_stem().and_then(|it| it.to_str()) else {
            continue;
        };
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        let tag = tag.to_lowercase().replace('-', "_");
        let lines = parse_properties(&content);
        // `de_de` helps somebody from Austria, too. English is there already, and `en_pt` is Pirate
        if let Some((short, _)) = tag.split_once('_')
            && short != "en"
        {
            let language = out.entry(short.to_owned()).or_default();
            for (key, line) in &lines {
                language.entry(key.clone()).or_insert_with(|| line.clone());
            }
        }
        out.entry(tag).or_default().extend(lines);
    }
    set_languages(out);
}

/// Languages that there are files for
pub fn installed(folder: &Path) -> Vec<String> {
    let mut out: Vec<String> = [downloaded(folder), own(folder)]
        .iter()
        .flat_map(|it| files(it))
        .filter_map(|path| Some(path.file_stem()?.to_str()?.replace('_', "-")))
        .collect();
    out.sort();
    out.dedup();
    out
}

fn read_list(answer: &Value) -> Result<Vec<Language>> {
    let languages = answer["languages"]
        .as_object()
        .ok_or("the list is not complete")?;
    if languages.len() >= MAX_LANGUAGES {
        return Err("the list is too long".to_owned());
    }
    let word = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let mut out: Vec<Language> = languages
        .iter()
        .map(|(id, data)| Language {
            id: id.clone(),
            name: word(&data["name"]),
            locale: word(&data["localeTag"]),
            progress: data["progress"].as_u64().unwrap_or(0),
            contributors: data["contributors"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|contributor| word(&contributor["name"]))
                .collect(),
        })
        // They become the name of a file and a part of an address
        .filter(|language| {
            let is_tag = |tag: &str| is_code(&tag.replace(['-', '_'], ""));
            language.progress > 0 && is_tag(&language.id) && is_tag(&language.locale)
        })
        .collect();
    out.sort_by(|a, b| a.locale.cmp(&b.locale));
    Ok(out)
}

async fn get(url: &str) -> Result<Vec<u8>> {
    let reply = request("GET", url, &[], None, LIMIT).await?;
    if !reply.is_ok() {
        return Err(format!("the answer was {}", reply.status));
    }
    if reply.body.len() > MAX_SIZE {
        return Err("the answer is too big".to_owned());
    }
    Ok(reply.body)
}

/// Languages on the website
pub async fn available(web: &Web) -> Result<Vec<Language>> {
    let answer = get(&web.languages).await?;
    read_list(&serde_json::from_slice(&answer).map_err(text)?)
}

/// Downloads one language after another. Says which ones, and what does not work. Those keep the
/// file that they had
pub async fn install(
    web: &Web,
    folder: &Path,
    languages: &[Language],
    mut progress: impl FnMut(&Language, Option<String>),
) -> Result<()> {
    let target = downloaded(folder);
    std::fs::create_dir_all(&target).map_err(text)?;
    let mut contents = BTreeMap::new();
    for language in languages {
        progress(language, None);
        let content = get(&format!("{}{}", web.language, language.id)).await;
        let content = content.map_err(|error| progress(language, Some(error)));
        contents.insert(language.locale.replace('-', "_"), content.ok());
    }
    if contents.values().all(Option::is_none) {
        return Ok(());
    }
    for old in files(&target) {
        let locale = old.file_stem().unwrap_or_default().to_string_lossy();
        if !contents.contains_key(&*locale) {
            std::fs::remove_file(&old).map_err(text)?;
        }
    }
    for (locale, content) in contents {
        if let Some(content) = content {
            std::fs::write(target.join(format!("{locale}.properties")), content).map_err(text)?;
        }
    }
    let status = json!({ "lastRefresh": u64::try_from(time::millis()).unwrap_or_default() });
    std::fs::write(target.join("status.json"), status.to_string()).map_err(text)?;
    reload(folder);
    Ok(())
}

/// Whether it is time to look for new translations
fn is_old(folder: &Path) -> bool {
    let status = std::fs::read(downloaded(folder).join("status.json")).unwrap_or_default();
    let status: Value = serde_json::from_slice(&status).unwrap_or_default();
    let last = status["lastRefresh"].as_i64().unwrap_or(0) / 1000;
    time::now() - last > KEEP
}

/// `auto-install-translations`. Nobody misses a message if there is no internet
pub async fn refresh(app: &App) {
    if !app.config().auto_install_translations || !is_old(&app.folder) {
        return;
    }
    if let Ok(languages) = available(&app.web).await {
        let _ = install(&app.web, &app.folder, &languages, |_, _| {}).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::text::tr;

    #[test]
    fn lists_are_checked() {
        let list = json!({ "cacheMaxAge": 1, "languages": {
            "de": { "name": "German", "localeTag": "de_DE", "progress": 100,
                    "contributors": [{ "name": "Eve", "translated": 5 }] },
            "../x": { "name": "Bad", "localeTag": "xx", "progress": 5, "contributors": [] },
            "xx": { "name": "Bad", "localeTag": "../../config", "progress": 5 },
            "fr": { "name": "French", "localeTag": "fr_FR", "progress": 0 },
        }});
        let list = read_list(&list).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].locale, "de_DE");
        assert_eq!(list[0].contributors, ["Eve"]);
        assert!(read_list(&json!([])).is_err());
    }

    #[test]
    fn own_lines_count_more() {
        let name = format!("puffperms-test-{}", crate::core::random::code(10));
        let folder = std::env::temp_dir().join(name);
        for (path, line) in [
            (
                "repository/tlh_XX",
                "luckperms.command.misc.none=pagh\nluckperms.a=1",
            ),
            ("custom/tlh_XX", "luckperms.command.misc.none=pagh!"),
            ("repository/en_PT", "luckperms.command.misc.none=Nay"),
        ] {
            let path = folder
                .join("translations")
                .join(path.to_owned() + ".properties");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, line).unwrap();
        }
        reload(&folder);
        assert_eq!(installed(&folder), ["en-PT", "tlh-XX"]);
        let none = tr("command.misc.none");
        assert_eq!(none.plain("tlh_xx"), "pagh!");
        assert_eq!(none.plain("tlh_yy"), "pagh");
        assert_eq!(none.plain("en_us"), "None");
        assert_eq!(none.plain("en_pt"), "Nay");
        std::fs::remove_dir_all(folder).unwrap();
    }
}

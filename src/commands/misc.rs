//! Commands for the whole server: info, sync, search, verbose, tree, export, import and
//! translations.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::bulk::Comparison;
use super::editor::failed;
use super::group::{Hit, tell_hits};
use super::{Call, Outcome, Stop, is_authorized};
use crate::app::{Level, Sender, VERSION};
use crate::backup::{self, Import};
use crate::core::engine::{CheckResult, Query, Subject};
use crate::core::node::{HolderType, Node};
use crate::core::text::{Text, empty};
use crate::core::time;
use crate::languages;
use crate::messages as m;
use crate::tree::Tree;
use crate::verbose::{Filter, Verbose};
use crate::web::{WebError, is_code, pack, unpack};

pub async fn run(call: &mut Call<'_>, name: &str) -> Outcome {
    match name {
        "info" => info(call).await,
        "sync" => sync(call).await,
        "networksync" => network_sync(call).await,
        "reloadconfig" => reload_config(call),
        "search" => search(call).await,
        "verbose" => verbose(call).await,
        "tree" => tree(call).await,
        "export" => export(call).await,
        "import" => import(call).await,
        "translations" => translations(call).await,
        _ => Err(m::command_not_recognised().into()),
    }
}

async fn info(call: &Call<'_>) -> Outcome {
    let app = call.app;
    let from = time::millis();
    let answered = app.storage.ping().await;
    if let Err(error) = &answered {
        app.warn(&format!("The storage does not answer: {error}"));
    }
    let users = app.loaded_users();
    let info = m::Info {
        version: VERSION.to_owned(),
        server_version: app.host.server_version(),
        storage: app.storage.name(),
        storage_ok: Some(answered.is_ok()),
        storage_ping: answered.is_ok().then(|| time::millis() - from),
        messaging: app.messages.as_ref().map(|it| it.name().to_owned()),
        contexts: app.static_contexts(),
        players: app.host.players().len(),
        uptime: time::now() - app.started,
        users: users.len(),
        groups: app.groups().len(),
        tracks: app.tracks().len(),
    };
    call.tell(m::info(&info));
    Ok(())
}

async fn sync_now(call: &Call<'_>) -> Outcome {
    let synced = call.app.sync().await;
    synced.map_err(|error| Stop::Failed(error, m::groups_load_error()))
}

async fn sync(call: &Call<'_>) -> Outcome {
    call.tell(m::update_task_request());
    sync_now(call).await?;
    call.tell(m::update_task_complete());
    Ok(())
}

async fn network_sync(call: &Call<'_>) -> Outcome {
    call.tell(m::update_task_request());
    sync_now(call).await?;
    call.tell(m::update_task_complete_network());
    let Some(messages) = &call.app.messages else {
        return Err(m::update_task_push_failure_not_setup().into());
    };
    let pushed = call.app.push_update().await;
    pushed.map_err(|error| Stop::Failed(error, m::update_task_push_failure()))?;
    call.tell(m::update_task_push_success(messages.name()));
    Ok(())
}

fn reload_config(call: &Call) -> Outcome {
    let reloaded = call.app.reload_config();
    reloaded.map_err(|error| Stop::Failed(error.clone(), m::plain_error(&error)))?;
    call.tell(m::reload_config_success());
    Ok(())
}

/// `/lp search [==|!=|~~|!~] <permission> [page]`
async fn search(call: &mut Call<'_>) -> Outcome {
    let comparison = Comparison::parse(&call.args.get(0)?);
    if comparison.is_none() {
        call.args.insert_first("==");
    }
    let comparison = comparison.unwrap_or(Comparison::Equal);
    let wanted = call.args.get(1)?;
    let page = call.args.page(2);
    call.tell(m::search_searching(&format!(
        "{} {wanted}",
        comparison.symbol()
    )));
    let hits = |name: &str, nodes: &mut dyn Iterator<Item = &Node>| -> Vec<Hit> {
        nodes
            .filter(|node| comparison.takes(node.key(), &wanted))
            .map(|node| Hit {
                name: name.to_owned(),
                node: node.clone(),
            })
            .collect()
    };
    let users = call.app.storage.users.all_users().await;
    let users = users.map_err(|error| Stop::Failed(error, m::user_load_error()))?;
    let users: Vec<Hit> = users
        .iter()
        .flat_map(|user| hits(user.display_name(), &mut user.nodes.iter()))
        .collect();
    let groups: Vec<Hit> = call
        .app
        .groups()
        .iter()
        .flat_map(|group| hits(&group.name, &mut group.nodes.iter()))
        .collect();
    let total = users.len() + groups.len();
    call.tell(m::search_result(total, users.len(), groups.len()));
    let show_node = comparison != Comparison::Equal;
    tell_hits(call, users, HolderType::User, page, show_node);
    tell_hits(call, groups, HolderType::Group, page, show_node);
    Ok(())
}

// ---- Verbose and tree -----------------------------------------------------------------------------------

async fn verbose(call: &mut Call<'_>) -> Outcome {
    let mode = call.args.get(0)?.to_lowercase();
    match mode.as_str() {
        "command" | "cmd" => verbose_command(call).await,
        "on" | "true" | "record" => {
            let text = call.args.from(1).join(" ");
            let filter = Filter::parse(&text)
                .map_err(|error| Stop::Say(m::verbose_invalid_filter(&text, &error)))?;
            let notify = mode != "record";
            Verbose::start(call.app, call.sender, filter, notify);
            call.tell(match (notify, text.is_empty()) {
                (true, true) => m::verbose_on(),
                (true, false) => m::verbose_on_query(&text),
                (false, true) => m::verbose_recording_on(),
                (false, false) => m::verbose_recording_on_query(&text),
            });
            Ok(())
        }
        "off" | "false" => {
            call.app.verbose.stop(call.sender);
            call.tell(m::verbose_off());
            Ok(())
        }
        "paste" | "upload" => {
            let Some(listener) = call.app.verbose.stop(call.sender) else {
                call.tell(m::verbose_off());
                return Ok(());
            };
            call.tell(m::verbose_upload_start());
            let code = call.app.web.upload(&listener.to_json(call.app)).await;
            let code = code.map_err(|error| failed(error, true))?;
            let url = format!("{}{code}", call.config().verbose_url);
            call.tell(m::verbose_results_url(&url));
            Ok(())
        }
        _ => Err(Stop::Usage),
    }
}

/// `/lp verbose command <me|player> <command>`
async fn verbose_command(call: &Call<'_>) -> Outcome {
    if call.args.len() < 3 {
        return Err(Stop::Usage);
    }
    let name = call.args.get(1)?;
    let is_me = name == "me" || name == "self" || name.eq_ignore_ascii_case(&call.sender.name);
    let player = if is_me {
        call.sender.id.as_deref().and_then(|id| call.app.online(id))
    } else {
        if !is_authorized(call.app, call.sender, "luckperms.verbose.command.others") {
            return Err(m::command_no_permission().into());
        }
        call.app.online(&name)
    };
    let player = player.ok_or_else(|| Stop::Say(m::user_not_online(&name)))?;
    let command = call.args.from(2).join(" ");
    let command = command.strip_prefix('/').unwrap_or(&command);
    call.tell(m::verbose_on_command(&player.name, command));
    Verbose::start(call.app, call.sender, Filter::default(), true);
    call.app.host.run_command(&player.id, command).await;
    let listener = call.app.verbose.stop(call.sender);
    call.tell(if listener.is_some_and(|listener| listener.matched > 0) {
        m::verbose_off_command()
    } else {
        m::verbose_off_command_no_checks()
    });
    Ok(())
}

/// `/lp tree [scope] [player]`
async fn tree(call: &Call<'_>) -> Outcome {
    let app = call.app;
    let scope = call.args.find(0).unwrap_or_default();
    let scope = scope.trim_matches('.');
    let scope = if scope == "*" { "" } else { scope };
    let user = match call.args.find(1) {
        Some(name) => {
            let player = app.online(&name);
            let user = player.and_then(|player| app.loaded_user(&player.id));
            Some(user.ok_or_else(|| Stop::Say(m::user_not_online(&name)))?)
        }
        None => None,
    };
    // On Puffkin, permissions start with the name of the plugin and a colon
    let namespace = format!("{}:", scope.to_lowercase());
    let known = app.known_permissions();
    let of_plugin = known.iter().filter(|it| it.starts_with(&namespace));
    let of_plugin = Tree::new(of_plugin.cloned());
    let all = Tree::new(known);
    let (part, prefix) = match all.find(scope) {
        Some(part) if scope.is_empty() => (part, String::new()),
        Some(part) => (part, format!("{}.", scope.to_lowercase())),
        None if !of_plugin.endings().is_empty() => (&of_plugin, String::new()),
        None => return Err(m::tree_empty().into()),
    };
    call.tell(m::tree_upload_start());
    let mut out = serde_json::json!({
        "metadata": {
            "time": time::for_web(time::now()),
            "root": if scope.is_empty() { "." } else { scope },
            "uploader": app.uploader(call.sender),
            "platform": "Puffkin",
        },
        "data": { "tree": part.to_json(&prefix) },
    });
    if let Some(user) = user {
        let query = Query::contextual(app.contexts_of(&user.id));
        let data = app.data(Subject::User(&user), &query);
        let checks: serde_json::Map<_, _> = part
            .endings()
            .into_iter()
            .map(|ending| format!("{prefix}{ending}"))
            .map(|permission| {
                let CheckResult { result, .. } = data.check(&permission);
                (permission, result.name().into())
            })
            .collect();
        out["metadata"]["referenceUser"] =
            serde_json::json!({ "name": user.display_name(), "uuid": user.id });
        out["data"]["checkResults"] = checks.into();
    }
    let code = app.web.upload(&out).await;
    let code = code.map_err(|error| failed(error, true))?;
    call.tell(m::tree_url(&format!("{}{code}", call.config().tree_url)));
    Ok(())
}

// ---- Export and import ----------------------------------------------------------------------------------

/// Tells the sender, and the console if that is somebody else
fn tell_both(call: &Call, text: Text) {
    if !call.sender.is_console() {
        call.app.host.log(Level::Info, &text.plain("en"));
    }
    call.tell(text);
}

/// A file right in the folder of the plugin
fn file_in_folder(folder: &Path, name: &str) -> Result<PathBuf, Stop> {
    let is_plain = !name.is_empty()
        && !name.contains(['/', '\\', ':'])
        && !matches!(name, "." | ".." | "config.yml");
    if is_plain {
        Ok(folder.join(name))
    } else {
        Err(m::file_not_within_directory(name).into())
    }
}

fn http_failed(error: WebError) -> Stop {
    match error {
        WebError::Status(status) => {
            Stop::Say(m::http_request_failure(status, WebError::reason(status)))
        }
        WebError::Unreachable(error) => Stop::Failed(error, m::http_unknown_failure()),
    }
}

async fn export(call: &mut Call<'_>) -> Outcome {
    let users = !call.args.remove_flag("--without-users");
    let groups = !call.args.remove_flag("--without-groups");
    let upload = call.args.remove_flag("--upload");
    let name = match call.args.find(0) {
        Some(name) => format!("{name}.json.gz"),
        None => format!("luckperms-{}.json.gz", time::for_file(time::now())),
    };
    let path = file_in_folder(&call.app.folder, &name)?;
    if !upload && path.exists() {
        return Err(m::export_file_already_exists(&name).into());
    }
    let who = call.app.name_and_place(call.sender);
    let say = |line: &str| tell_both(call, m::export_log(line));
    let data = backup::export(call.app, &who, users, groups, say).await;
    let data = data.map_err(|error| Stop::Failed(error, m::export_file_failure()))?;
    if upload {
        say("Finished gathering data, uploading data...");
        let code = call.app.web.upload(&data).await.map_err(http_failed)?;
        tell_both(call, m::export_web_success(&code, call.label));
        return Ok(());
    }
    say("Finished gathering data, writing file...");
    let written = pack(&data)
        .and_then(|packed| std::fs::write(&path, packed).map_err(|error| error.to_string()));
    written.map_err(|error| Stop::Failed(error, m::export_file_failure()))?;
    tell_both(call, m::export_file_success(&name));
    Ok(())
}

async fn import(call: &mut Call<'_>) -> Outcome {
    let upload = call.args.remove_flag("--upload");
    let replace = call.args.remove_flag("--replace");
    let name = call.args.get(0)?;
    let data = if upload {
        if !is_code(&name) {
            return Err(m::import_web_invalid_code(&name).into());
        }
        call.app.web.download(&name).await.map_err(http_failed)?
    } else {
        let mut path = file_in_folder(&call.app.folder, &name)?;
        if !path.exists() && !name.contains('.') {
            path = path.with_extension("json.gz");
        }
        if !path.exists() {
            return Err(m::import_file_doesnt_exist(&name).into());
        }
        let bytes = std::fs::read(&path)
            .map_err(|error| Stop::Failed(error.to_string(), m::import_file_not_readable(&name)))?;
        unpack(&bytes).map_err(|error| Stop::Failed(error, m::import_file_read_failure()))?
    };
    if !data.is_object() {
        return Err(m::import_unable_to_read(&name).into());
    }
    let from = time::millis();
    tell_both(call, m::import_start());
    if Import::is_from_editor(&data) {
        tell_both(
            call,
            m::import_info(
                "The data appears to be from a web editor upload - attempting to recover from it",
            ),
        );
    }
    let import = Import::read(&data);
    let total = import.total();
    let last = std::cell::Cell::new(from);
    let progress = |done: usize| {
        if time::millis() - last.get() > 2000 {
            last.set(time::millis());
            let percent = done * 100 / total.max(1);
            tell_both(call, m::import_progress(percent, done, total));
        }
    };
    let done = import.run(call.app, !replace, progress).await;
    done.map_err(|error| Stop::Failed(error.clone(), m::plain_error(&error)))?;
    #[expect(clippy::cast_precision_loss, reason = "nobody waits for so long")]
    let seconds = (time::millis() - from) as f64 / 1000.0;
    tell_both(call, m::import_end_complete(seconds));
    Ok(())
}

// ---- Translations ---------------------------------------------------------------------------------------

async fn translations(call: &Call<'_>) -> Outcome {
    call.tell(m::translations_searching());
    let available = languages::available(&call.app.web).await;
    let available =
        available.map_err(|error| Stop::Failed(error, m::translations_searching_error()))?;
    let folder = &call.app.folder;
    let wants_install = call.args.find(0);
    if wants_install.is_some_and(|word| word.eq_ignore_ascii_case("install")) {
        call.tell(m::translations_installing());
        let (app, sender): (_, Rc<Sender>) = (call.app, Rc::new(call.sender.clone()));
        let progress = |language: &languages::Language, error: Option<String>| match error {
            None => sender.tell(m::translations_installing_specific(&language.locale)),
            Some(error) => {
                sender.tell(m::translations_download_error(&language.locale));
                app.warn(&format!("Cannot download {}: {error}", language.locale));
            }
        };
        let installed = languages::install(&call.app.web, folder, &available, progress).await;
        installed.map_err(|error| Stop::Failed(error, m::translations_searching_error()))?;
        call.tell(m::translations_install_complete());
        return Ok(());
    }
    call.tell(m::installed_translations(&languages::installed(folder)));
    call.tell(m::available_translations_header());
    for language in &available {
        call.tell(m::available_translations_entry(
            &language.locale.replace('_', "-"),
            &language.name,
            language.progress,
            &language.contributors,
        ));
    }
    call.tell(m::prefixed(empty()));
    call.tell(m::translations_download_prompt(call.label));
    Ok(())
}

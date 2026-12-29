//! `/lp user NAME …`, as far as groups do not have the same command.

use super::{Call, Edit, Outcome, Owner, Stop};
use crate::app::{App, tidy};
use crate::core::engine::{Query, Subject};
use crate::core::holder::{Holder, TrackMove, User};
use crate::core::node::Node;
use crate::core::text::text;
use crate::messages as m;

/// Says whether there is such a command
pub async fn run(
    call: &mut Call<'_>,
    name: &str,
    above: &str,
    edit: &mut Edit<User>,
) -> Result<bool, Stop> {
    match (above, name) {
        ("", "info") => info(call, &edit.now)?,
        ("", "promote") => promote(call, edit).await?,
        ("", "demote") => demote(call, edit).await?,
        ("", "clone") => clone(call, &edit.now).await?,
        _ => return Ok(false),
    }
    Ok(true)
}

/// The groups right above, first those that stay
pub fn tell_parents<'a>(call: &Call, nodes: impl Iterator<Item = &'a Node>) {
    let (temporary, permanent): (Vec<&Node>, Vec<&Node>) = nodes
        .filter(|node| node.value && node.group_name().is_some())
        .partition(|node| node.is_temporary());
    if !permanent.is_empty() {
        call.tell(m::info_parent_header());
        for node in permanent {
            call.tell(m::info_parent_node_entry(node));
        }
    }
    if !temporary.is_empty() {
        call.tell(m::info_temp_parent_header());
        for node in temporary {
            call.tell(m::info_parent_temporary_node_entry(node));
        }
    }
}

fn info(call: &Call, user: &User) -> Outcome {
    call.view(user)?;
    let online = call.app.online(&user.id).is_some();
    let username = user.username.as_deref().unwrap_or("Unknown");
    let bedrock = username.starts_with('.');
    call.tell(m::user_info_general(username, &user.id, bedrock, online));
    tell_parents(call, user.nodes.iter());

    let current = online.then(|| call.app.current(&user.id)).flatten();
    let active = current.is_some();
    let contexts = current.map_or_else(|| call.app.static_contexts(), |(contexts, _)| contexts);
    let query = Query::contextual(contexts.clone());
    let meta = call.app.data(Subject::User(user), &query).meta;
    call.tell(m::info_contextual_data(&m::Contextual {
        contexts: Some(&contexts),
        active,
        prefix: meta.prefix.as_deref(),
        suffix: meta.suffix.as_deref(),
        primary_group: meta.primary_group.as_deref(),
        meta: &meta.meta,
    }));
    Ok(())
}

/// Finds out which track is meant if there is no name
fn choose_track(call: &mut Call) -> Outcome {
    if !call.args.is_empty() {
        return Ok(());
    }
    let tracks = call.app.tracks();
    let name = match &tracks[..] {
        [track] => &track.name,
        _ if tracks.iter().any(|track| track.name == "default") => "default",
        _ => return Err(m::user_track_error_ambiguous_track_selection().into()),
    };
    call.args.push(name);
    Ok(())
}

async fn promote(call: &mut Call<'_>, edit: &mut Edit<User>) -> Outcome {
    call.modify(&edit.now)?;
    let add_to_first = !call.args.remove_flag("--dont-add-to-first");
    let quiet = call.args.remove_flag("-s");
    choose_track(call)?;
    let track = call.find_long_track(&call.args.get(0)?)?;
    let contexts = call.args.contexts(1, call.app);
    call.check_contexts(&contexts)?;
    let result = track.promote(
        &mut edit.now,
        &contexts,
        &|group| call.app.group(group).is_some(),
        &|group| call.may_use(&[&track.name, group]) && call.is_member(group, &contexts),
        add_to_first,
    );
    let name = App::user_name(&edit.now);
    let (said, path) = match result {
        TrackMove::Moved { from, to } => (
            m::user_promote_success(&name, &track.name, &from, &to, &contexts),
            Some(m::track_path_highlighted_progression(
                &track.groups,
                &from,
                &to,
                false,
            )),
        ),
        TrackMove::AddedToFirst(Some(group)) => (
            m::user_track_added_to_first(&name, &track.name, &group, &contexts),
            None,
        ),
        TrackMove::AddedToFirst(None) => {
            return Err(m::user_promote_not_on_track(&name, &track.name).into());
        }
        TrackMove::EndOfTrack => {
            return Err(m::user_promote_error_endoftrack(&track.name, &name).into());
        }
        TrackMove::Malformed(group) => {
            return Err(m::user_promote_error_malformed(&group).into());
        }
        TrackMove::Ambiguous => return Err(m::track_ambiguous_call(&name).into()),
        _ => return Err(m::command_no_permission().into()),
    };
    call.save_user(&edit.before, &edit.now).await?;
    call.tell(said);
    if let Some(path) = path.filter(|_| !quiet) {
        call.tell(path);
    }
    let words = ["promote".into(), (&track.name).into(), (&contexts).into()];
    call.log(Owner::User(edit.now.clone()).target(), words);
    Ok(())
}

async fn demote(call: &mut Call<'_>, edit: &mut Edit<User>) -> Outcome {
    call.modify(&edit.now)?;
    let remove_from_first = !call.args.remove_flag("--dont-remove-from-first");
    let quiet = call.args.remove_flag("-s");
    choose_track(call)?;
    let track = call.find_long_track(&call.args.get(0)?)?;
    let contexts = call.args.contexts(1, call.app);
    call.check_contexts(&contexts)?;
    let result = track.demote(
        &mut edit.now,
        &contexts,
        &|group| call.app.group(group).is_some(),
        &|group| call.may_use(&[&track.name, group]) && call.is_member(group, &contexts),
        remove_from_first,
    );
    let name = App::user_name(&edit.now);
    let (said, path) = match result {
        TrackMove::Moved { from, to } => (
            m::user_demote_success(&name, &track.name, &from, &to, &contexts),
            Some(m::track_path_highlighted_progression(
                &track.groups,
                &to,
                &from,
                true,
            )),
        ),
        TrackMove::RemovedFromFirst(Some(group)) => {
            (m::user_demote_endoftrack(&track.name, &name, &group), None)
        }
        TrackMove::RemovedFromFirst(None) => {
            return Err(m::user_demote_endoftrack_not_removed(&track.name, &name).into());
        }
        TrackMove::NotOnTrack => {
            return Err(m::user_track_error_not_contain_group(&name, &track.name).into());
        }
        TrackMove::Malformed(group) => {
            return Err(m::user_demote_error_malformed(&group).into());
        }
        TrackMove::Ambiguous => return Err(m::track_ambiguous_call(&name).into()),
        _ => return Err(m::command_no_permission().into()),
    };
    call.save_user(&edit.before, &edit.now).await?;
    call.tell(said);
    if let Some(path) = path.filter(|_| !quiet) {
        call.tell(path);
    }
    let words = ["demote".into(), (&track.name).into(), (&contexts).into()];
    call.log(Owner::User(edit.now.clone()).target(), words);
    Ok(())
}

async fn clone(call: &mut Call<'_>, user: &User) -> Outcome {
    call.view(user)?;
    let id = call.user_id(&call.args.get(0)?).await?;
    let before = call.load_user(&id).await?;
    call.modify(&before)?;
    let mut other = before.clone();
    other.nodes = user.nodes.clone();
    other.primary_group.clone_from(&user.primary_group);
    tidy(&mut other);
    call.save_user(&before, &other).await?;
    call.tell(m::clone_success(
        text(user.display_name()),
        text(other.display_name()),
    ));
    let words = ["clone".into(), user.display_name().into()];
    call.log(Owner::User(other.clone()).target(), words);
    debug_assert_eq!(other.id(), before.id());
    Ok(())
}

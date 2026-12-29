//! Commands that users and groups have in common: `permission`, `parent`, `meta` and a few more.

use fancy_regex::Regex;

use super::{Call, Edit, Outcome, Owner, page_of};
use crate::core::config::PrimaryGroupCalculation;
use crate::core::context::ContextSet;
use crate::core::duration::duration_long;
use crate::core::engine::{Query, Tristate};
use crate::core::holder::{Holder, HolderId, Mutation, TemporaryMerge, Track};
use crate::core::node::{ChatMetaType, Equality, Node, NodeKind};
use crate::core::text::{Text, empty, text};
use crate::core::{shorthand, time};
use crate::messages as m;

/// Lines of `permission info` and `parent info` on one page
const PAGE: usize = 19;

pub async fn run(call: &mut Call<'_>, above: &str, name: &str, edit: Edit<Owner>) -> Outcome {
    match (above, name) {
        ("permission", "info") => permission_info(call, &edit.now),
        ("permission", "set") => permission_set(call, edit).await,
        ("permission", "settemp") => permission_set_temp(call, edit).await,
        ("permission", "unset") => permission_unset(call, edit).await,
        ("permission", "unsettemp") => permission_unset_temp(call, edit).await,
        ("permission", "check") => permission_check(call, &edit.now),
        ("permission", "clear") => permission_clear(call, edit).await,
        ("parent", "info") => parent_info(call, &edit.now),
        ("parent", "set") => parent_set(call, edit).await,
        ("parent", "settrack") => parent_set_track(call, edit).await,
        ("parent", "add") => parent_add(call, edit).await,
        ("parent", "addtemp") => parent_add_temp(call, edit).await,
        ("parent", "remove") => parent_remove(call, edit).await,
        ("parent", "removetemp") => parent_remove_temp(call, edit).await,
        ("parent", "clear") => parent_clear(call, edit).await,
        ("parent", "cleartrack") => parent_clear_track(call, edit).await,
        ("parent", "switchprimarygroup") => switch_primary_group(call, edit).await,
        ("meta", "info") => meta_info(call, &edit.now),
        ("meta", "set") => meta_set(call, edit).await,
        ("meta", "settemp") => meta_set_temp(call, edit).await,
        ("meta", "unset") => meta_unset(call, edit, false).await,
        ("meta", "unsettemp") => meta_unset(call, edit, true).await,
        ("meta", "clear") => meta_clear(call, edit).await,
        ("meta", _) => chat_meta(call, name, edit).await,
        (_, "showtracks") => show_tracks(call, &edit.now),
        (_, "clear") => clear(call, edit).await,
        _ => Err(m::command_not_recognised().into()),
    }
}

/// How `info` sorts its lines. Gives whether to sort by name, and whether to turn it around
fn sort_mode(call: &Call) -> (bool, bool) {
    for at in 0..call.args.len() {
        let word = call.args.find(at).unwrap_or_default().to_lowercase();
        return match word.as_str() {
            "!" | "reverse" | "reversed" | "!priority" => (false, true),
            "priority" => (false, false),
            "alphabetically" | "abc" => (true, false),
            "!alphabetically" | "!abc" => (true, true),
            _ => continue,
        };
    }
    (false, false)
}

fn sort(nodes: &mut [&Node], call: &Call) {
    let (by_name, reversed) = sort_mode(call);
    if by_name {
        nodes.sort_by(|a, b| a.key().cmp(b.key()).then_with(|| a.compare_with_context(b)));
    }
    if reversed {
        nodes.reverse();
    }
}

fn count_and_remove(owner: &mut Owner, takes: impl Fn(&Node) -> bool) -> usize {
    let before = owner.nodes().len();
    owner.nodes_mut().remove_if(takes);
    before - owner.nodes().len()
}

/// `clear` without contexts means everywhere
fn is_in(node: &Node, contexts: &ContextSet) -> bool {
    contexts.is_empty() || node.contexts == *contexts
}

// ---- permission ---------------------------------------------------------------------------------

fn permission_info(call: &Call, owner: &Owner) -> Outcome {
    call.view(owner)?;
    let name = call.name(owner);
    let mut nodes: Vec<&Node> = owner
        .nodes()
        .iter()
        .filter(|node| {
            let parent = node.value
                && node
                    .group_name()
                    .is_some_and(|group| call.app.group(group).is_some());
            !parent && !node.is_meta_or_chat_meta()
        })
        .collect();
    if nodes.is_empty() {
        call.tell(m::permission_info_no_data(&name));
        return Ok(());
    }
    sort(&mut nodes, call);
    let total = nodes.len();
    let (nodes, page, pages) = page_of(&nodes, call.args.page(0), PAGE);
    call.tell(m::permission_info(&name, page, pages, total));
    for node in nodes {
        call.tell(m::permission_info_node_entry(node, &name, &call.undo()));
    }
    Ok(())
}

/// Checks a permission that somebody typed
fn typed_node(
    call: &Call,
    owner: &Owner,
    key: &str,
    contexts: &ContextSet,
) -> Result<Node, super::Stop> {
    if key.is_empty() {
        return Err(m::invalid_permission_empty().into());
    }
    call.check_contexts(contexts)?;
    call.check_owner(owner, contexts)?;
    call.check_arguments(&[key])?;
    let node = Node::new(key).contexts(contexts.clone());
    call.check_node(&node, contexts)?;
    Ok(node)
}

/// A mistake in something like `some.{a,b}` is worth a warning
fn warn_about_shorthand(call: &Call, node: &Node) {
    if node.is_permission()
        && node.key().contains(['{', '('])
        && let Err(error) = shorthand::expand(node.key())
    {
        call.tell(m::shorthand_parse_error(node.key(), &error));
    }
}

async fn permission_set(call: &mut Call<'_>, mut edit: Edit<Owner>) -> Outcome {
    call.modify(&edit.now)?;
    let key = call.args.get(0)?;
    let value = call.args.bool_or_insert(1);
    let contexts = call.args.contexts(2, call.app);
    let node = typed_node(call, &edit.now, &key, &contexts)?.value(value);
    warn_about_shorthand(call, &node);
    let name = call.name(&edit.now);
    if !edit.now.set_node(node).is_success() {
        return Err(m::already_haspermission(&name, &key, &contexts).into());
    }
    let said = m::setpermission_success(&key, value, &name, &contexts);
    let words = [
        "permission".into(),
        "set".into(),
        (&key).into(),
        value.into(),
        (&contexts).into(),
    ];
    call.finish(&edit, said, words).await
}

async fn permission_set_temp(call: &mut Call<'_>, mut edit: Edit<Owner>) -> Outcome {
    call.modify(&edit.now)?;
    let key = call.args.get(0)?;
    let value = call.args.bool_or_insert(1);
    let seconds = call.args.duration(2)?;
    let merge = call.args.take_merge(3, &call.app.config());
    let contexts = call.args.contexts(3, call.app);
    let node = typed_node(call, &edit.now, &key, &contexts)?.value(value);
    warn_about_shorthand(call, &node);
    let name = call.name(&edit.now);
    let Some(seconds) = set_temporary(&mut edit.now, node, seconds, merge) else {
        return Err(m::already_has_temp_permission(&name, &key, &contexts).into());
    };
    let said = m::setpermission_temp_success(&key, value, &name, seconds, &contexts);
    let words = [
        "permission".into(),
        "settemp".into(),
        (&key).into(),
        value.into(),
        duration_long(seconds).into(),
        (&contexts).into(),
    ];
    call.finish(&edit, said, words).await
}

/// Gives the seconds that the node has now, which can be more than before
fn set_temporary(
    owner: &mut Owner,
    node: Node,
    seconds: i64,
    merge: TemporaryMerge,
) -> Option<i64> {
    let now = time::now();
    let node = node.expiry(Some(now.saturating_add(seconds)));
    let (result, merged) = owner.set_temporary(node, merge, now);
    result.is_success().then(|| merged.seconds_left(now))
}

async fn permission_unset(call: &mut Call<'_>, mut edit: Edit<Owner>) -> Outcome {
    call.modify(&edit.now)?;
    let key = call.args.get(0)?;
    let contexts = call.args.contexts(1, call.app);
    let node = typed_node(call, &edit.now, &key, &contexts)?;
    let name = call.name(&edit.now);
    if !edit.now.unset_node(&node).is_success() {
        return Err(m::does_not_have_permission(&name, &key, &contexts).into());
    }
    edit.now.give_default();
    let said = m::unsetpermission_success(&key, &name, &contexts);
    let words = [
        "permission".into(),
        "unset".into(),
        (&key).into(),
        (&contexts).into(),
    ];
    call.finish(&edit, said, words).await
}

async fn permission_unset_temp(call: &mut Call<'_>, mut edit: Edit<Owner>) -> Outcome {
    call.modify(&edit.now)?;
    let key = call.args.get(0)?;
    let seconds = call.args.find_duration(1)?;
    let contexts = call
        .args
        .contexts(if seconds.is_some() { 2 } else { 1 }, call.app);
    let node = typed_node(call, &edit.now, &key, &contexts)?;
    let name = call.name(&edit.now);
    let (result, shorter) = unset_temporary(&mut edit.now, node, seconds);
    if !result.is_success() {
        return Err(m::does_not_have_temp_permission(&name, &key, &contexts).into());
    }
    let said = match (&shorter, seconds) {
        (Some(node), Some(seconds)) => m::unset_temp_permission_subtract_success(
            node.key(),
            node.value,
            &name,
            node.seconds_left(time::now()),
            &contexts,
            seconds,
        ),
        _ => m::unset_temp_permission_success(&key, &name, &contexts),
    };
    let words = [
        "permission".into(),
        "unsettemp".into(),
        (&key).into(),
        (&contexts).into(),
    ];
    call.finish(&edit, said, words).await
}

/// Takes a temporary node away, or only some of its time
fn unset_temporary(
    owner: &mut Owner,
    node: Node,
    seconds: Option<i64>,
) -> (Mutation, Option<Node>) {
    let now = time::now();
    let node = node.expiry(Some(now + 10));
    match seconds {
        Some(seconds) => owner.shorten_node(&node, seconds, now),
        None => (owner.unset_node(&node), None),
    }
}

fn permission_check(call: &Call, owner: &Owner) -> Outcome {
    call.view(owner)?;
    let permission = call.args.get(0)?;
    if permission.is_empty() {
        return Err(m::invalid_permission_empty().into());
    }
    let name = call.name(owner);
    let resolved = call
        .app
        .with_world(|world| world.resolve(owner.subject(), &Query::EVERYTHING));
    let id = owner.id();
    let config = call.config();
    let own_origin = id.origin();
    let is_inherited = |node: &Node| node.origin.as_ref() != Some(&own_origin);
    let matches = |node: &&Node| {
        node.key() == permission
            || config.apply_shorthand
                && shorthand::expand(node.key()).is_ok_and(|all| all.contains(&permission))
            || config.apply_regex
                && matches!(node.kind(), NodeKind::Regex(pattern)
                    if Regex::new(&format!("^(?:{pattern})$"))
                        .is_ok_and(|regex| regex.is_match(&permission).unwrap_or(false)))
    };
    let matches_wildcard = |node: &&Node| {
        let key = node.key();
        let wildcard = config.apply_wildcards
            && node.is_wildcard()
            && (matches!(key, "*" | "'*'") || permission.starts_with(&key[..key.len() - 1]));
        let sponge = config.apply_sponge_wildcards
            && key
                .rfind('.')
                .is_some_and(|end| end > 0 && permission.starts_with(&key[..end]));
        wildcard || sponge
    };
    let line = |node: &Node| {
        let value = Tristate::from_bool(node.value);
        if is_inherited(node) {
            let origin = node.origin_name();
            m::permission_check_info_inherited(&name, node.key(), value, &node.contexts, origin)
        } else {
            m::permission_check_info_directly(&name, node.key(), value, &node.contexts)
        }
    };
    call.tell(m::permission_check_info_header(&permission));
    let (inherited, own): (Vec<&Node>, Vec<&Node>) = resolved
        .iter()
        .filter(matches)
        .partition(|node| is_inherited(node));
    if own.is_empty() {
        call.tell(m::permission_check_info_not_directly(&name, &permission));
    }
    own.iter().for_each(|node| call.tell(line(node)));
    if inherited.is_empty() {
        call.tell(m::permission_check_info_not_inherited(&name, &permission));
    }
    inherited.iter().for_each(|node| call.tell(line(node)));
    resolved
        .iter()
        .filter(matches_wildcard)
        .for_each(|node| call.tell(line(node)));
    call.tell(m::prefixed(empty()));

    // What really counts right now, which is only clear for somebody who is online
    let online = match &id {
        HolderId::User(id) => call.app.online(id).and_then(|_| call.app.current(id)),
        HolderId::Group(_) => None,
    };
    let (contexts, result) = if let Some((contexts, data)) = online {
        (contexts, data.check(&permission))
    } else {
        let contexts = call.app.static_contexts();
        let query = Query::contextual(contexts.clone());
        let data = call.app.data(owner.subject(), &query);
        (contexts, data.check(&permission))
    };
    call.tell(m::permission_check_result(
        &permission,
        result.result,
        result.processor,
        result.node.as_ref(),
        &contexts,
    ));
    Ok(())
}

async fn permission_clear(call: &mut Call<'_>, mut edit: Edit<Owner>) -> Outcome {
    call.modify(&edit.now)?;
    let contexts = call.args.contexts(0, call.app);
    call.check_contexts(&contexts)?;
    call.check_owner(&edit.now, &contexts)?;
    let amount = count_and_remove(&mut edit.now, |node| {
        node.is_permission() && is_in(node, &contexts)
    });
    let said = m::permission_clear_success(&call.name(&edit.now), &contexts, amount);
    let words = ["permission".into(), "clear".into(), (&contexts).into()];
    call.finish(&edit, said, words).await
}

// ---- parent -------------------------------------------------------------------------------------

fn parent_info(call: &Call, owner: &Owner) -> Outcome {
    call.view(owner)?;
    let name = call.name(owner);
    let mut nodes: Vec<&Node> = owner
        .nodes()
        .iter()
        .filter(|node| node.value && node.group_name().is_some())
        .collect();
    if nodes.is_empty() {
        call.tell(m::parent_info_no_data(&name));
        return Ok(());
    }
    sort(&mut nodes, call);
    let total = nodes.len();
    let (nodes, page, pages) = page_of(&nodes, call.args.page(0), PAGE);
    call.tell(m::parent_info(&name, page, pages, total));
    for node in nodes {
        call.tell(m::parent_info_node_entry(node, &name, &call.undo()));
    }
    Ok(())
}

/// Whether the sender may put this holder into a group
fn check_parent(call: &Call, owner: &Owner, group: &str, contexts: &ContextSet) -> Outcome {
    call.check_contexts(contexts)?;
    call.check_owner(owner, contexts)?;
    call.check_member(group, contexts)?;
    call.check_arguments(&[group])
}

async fn parent_set(call: &mut Call<'_>, mut edit: Edit<Owner>) -> Outcome {
    call.modify(&edit.now)?;
    let group = call.find_group(&call.args.group_name(0)?)?;
    let contexts = call.args.contexts(1, call.app);
    check_parent(call, &edit.now, &group.name, &contexts)?;
    count_and_remove(&mut edit.now, |node| {
        node.group_name().is_some() && node.contexts == contexts
    });
    let node = Node::parent(&group.name).contexts(contexts.clone());
    edit.now.set_node(node);
    if let Owner::User(user) = &mut edit.now {
        user.set_primary_group(&group.name);
    }
    let shown = call.app.group_name(&group);
    let said = m::set_parent_success(&call.name(&edit.now), &shown, &contexts);
    let words = [
        "parent".into(),
        "set".into(),
        (&group.name).into(),
        (&contexts).into(),
    ];
    call.finish(&edit, said, words).await
}

async fn parent_set_track(call: &mut Call<'_>, mut edit: Edit<Owner>) -> Outcome {
    call.modify(&edit.now)?;
    let track = call.find_long_track(&call.args.get(0)?)?;
    let wanted = match call.args.number(1).filter(|&number| number > 0) {
        Some(number) => usize::try_from(number - 1)
            .ok()
            .and_then(|at| track.groups.get(at).cloned())
            .ok_or_else(|| m::does_not_exist(&number.to_string()))?,
        None => call.args.group_name(1)?,
    };
    if !track.contains(&wanted) {
        return Err(m::track_does_not_contain(&track.name, &wanted).into());
    }
    let contexts = call.args.contexts(2, call.app);
    let group = call.find_group(&wanted)?;
    call.check_contexts(&contexts)?;
    call.check_owner(&edit.now, &contexts)?;
    call.check_member(&group.name, &contexts)?;
    call.check_arguments(&[&track.name, &group.name])?;
    count_and_remove(&mut edit.now, |node| {
        is_on(node, &track) && node.contexts == contexts
    });
    let node = Node::parent(&group.name).contexts(contexts.clone());
    edit.now.set_node(node);
    edit.now.give_default();
    let shown = call.app.group_name(&group);
    let name = call.name(&edit.now);
    let said = m::set_track_parent_success(&name, &track.name, &shown, &contexts);
    let words = [
        "parent".into(),
        "settrack".into(),
        (&track.name).into(),
        (&group.name).into(),
        (&contexts).into(),
    ];
    call.finish(&edit, said, words).await
}

fn is_on(node: &Node, track: &Track) -> bool {
    node.group_name().is_some_and(|group| track.contains(group))
}

async fn parent_add(call: &mut Call<'_>, mut edit: Edit<Owner>) -> Outcome {
    call.modify(&edit.now)?;
    let group = call.find_group(&call.args.group_name(0)?)?;
    let contexts = call.args.contexts(1, call.app);
    check_parent(call, &edit.now, &group.name, &contexts)?;
    let (name, shown) = (call.name(&edit.now), call.app.group_name(&group));
    let node = Node::parent(&group.name).contexts(contexts.clone());
    if !edit.now.set_node(node).is_success() {
        return Err(m::already_inherits(&name, &shown, &contexts).into());
    }
    let said = m::set_inherit_success(&name, &shown, &contexts);
    let words = [
        "parent".into(),
        "add".into(),
        (&group.name).into(),
        (&contexts).into(),
    ];
    call.finish(&edit, said, words).await
}

async fn parent_add_temp(call: &mut Call<'_>, mut edit: Edit<Owner>) -> Outcome {
    call.modify(&edit.now)?;
    let group = call.args.group_name(0)?;
    let seconds = call.args.duration(1)?;
    let merge = call.args.take_merge(2, &call.app.config());
    let contexts = call.args.contexts(2, call.app);
    let group = call.find_group(&group)?;
    check_parent(call, &edit.now, &group.name, &contexts)?;
    let (name, shown) = (call.name(&edit.now), call.app.group_name(&group));
    let node = Node::parent(&group.name).contexts(contexts.clone());
    let itself = edit.now.id() == HolderId::Group(group.name.clone());
    let set = (!itself).then(|| set_temporary(&mut edit.now, node, seconds, merge));
    let Some(seconds) = set.flatten() else {
        return Err(m::already_temp_inherits(&name, &shown, &contexts).into());
    };
    let said = m::set_temp_inherit_success(&name, &shown, seconds, &contexts);
    let words = [
        "parent".into(),
        "addtemp".into(),
        (&group.name).into(),
        duration_long(seconds).into(),
        (&contexts).into(),
    ];
    call.finish(&edit, said, words).await
}

/// The name of a group that may be gone already
fn old_group(call: &Call) -> Result<String, super::Stop> {
    let name = call.args.get(0)?.to_lowercase();
    if name.is_empty() {
        return Err(super::Stop::Usage);
    }
    Ok(call.app.find_group(&name).map_or(name, |group| group.name))
}

async fn parent_remove(call: &mut Call<'_>, mut edit: Edit<Owner>) -> Outcome {
    call.modify(&edit.now)?;
    let group = old_group(call)?;
    let contexts = call.args.contexts(1, call.app);
    check_parent(call, &edit.now, &group, &contexts)?;
    let config = call.config();
    if let Owner::User(user) = &edit.now
        && config.prevent_primary_group_removal
        && config.primary_group_calculation == PrimaryGroupCalculation::Stored
        && contexts.is_empty()
        && user.stored_primary_group() == group
    {
        return Err(m::user_removegroup_error_primary().into());
    }
    let name = call.name(&edit.now);
    let node = Node::parent(&group).contexts(contexts.clone());
    if !edit.now.unset_node(&node).is_success() {
        return Err(m::does_not_inherit(&name, text(&group), &contexts).into());
    }
    edit.now.give_default();
    let said = m::unset_inherit_success(&name, text(&group), &contexts);
    let words = [
        "parent".into(),
        "remove".into(),
        (&group).into(),
        (&contexts).into(),
    ];
    call.finish(&edit, said, words).await
}

async fn parent_remove_temp(call: &mut Call<'_>, mut edit: Edit<Owner>) -> Outcome {
    call.modify(&edit.now)?;
    let group = old_group(call)?;
    let seconds = call.args.find_duration(1)?;
    let contexts = call
        .args
        .contexts(if seconds.is_some() { 2 } else { 1 }, call.app);
    check_parent(call, &edit.now, &group, &contexts)?;
    let name = call.name(&edit.now);
    let node = Node::parent(&group).contexts(contexts.clone());
    let (result, shorter) = unset_temporary(&mut edit.now, node, seconds);
    if !result.is_success() {
        return Err(m::does_not_temp_inherit(&name, text(&group), &contexts).into());
    }
    edit.now.give_default();
    let said = match (&shorter, seconds) {
        (Some(node), Some(seconds)) => m::unset_temp_inherit_subtract_success(
            &name,
            text(&group),
            node.seconds_left(time::now()),
            &contexts,
            seconds,
        ),
        _ => m::unset_temp_inherit_success(&name, text(&group), &contexts),
    };
    let words = [
        "parent".into(),
        "removetemp".into(),
        (&group).into(),
        (&contexts).into(),
    ];
    call.finish(&edit, said, words).await
}

async fn parent_clear(call: &mut Call<'_>, mut edit: Edit<Owner>) -> Outcome {
    call.modify(&edit.now)?;
    let contexts = call.args.contexts(0, call.app);
    call.check_contexts(&contexts)?;
    call.check_owner(&edit.now, &contexts)?;
    let before = edit.now.nodes().len();
    count_and_remove(&mut edit.now, |node| {
        node.group_name().is_some() && is_in(node, &contexts)
    });
    edit.now.give_default();
    let amount = before.saturating_sub(edit.now.nodes().len());
    let said = m::parent_clear_success(&call.name(&edit.now), &contexts, amount);
    let words = ["parent".into(), "clear".into(), (&contexts).into()];
    call.finish(&edit, said, words).await
}

async fn parent_clear_track(call: &mut Call<'_>, mut edit: Edit<Owner>) -> Outcome {
    call.modify(&edit.now)?;
    let track = call.find_long_track(&call.args.get(0)?)?;
    let contexts = call.args.contexts(1, call.app);
    call.check_contexts(&contexts)?;
    call.check_owner(&edit.now, &contexts)?;
    call.check_arguments(&[&track.name])?;
    let before = edit.now.nodes().len();
    count_and_remove(&mut edit.now, |node| {
        is_on(node, &track) && is_in(node, &contexts)
    });
    edit.now.give_default();
    let amount = before.saturating_sub(edit.now.nodes().len());
    let name = call.name(&edit.now);
    let said = m::parent_clear_track_success(&name, &track.name, &contexts, amount);
    let words = [
        "parent".into(),
        "cleartrack".into(),
        (&track.name).into(),
        (&contexts).into(),
    ];
    call.finish(&edit, said, words).await
}

async fn switch_primary_group(call: &mut Call<'_>, mut edit: Edit<Owner>) -> Outcome {
    call.modify(&edit.now)?;
    match call.config().primary_group_calculation {
        PrimaryGroupCalculation::Stored => {}
        PrimaryGroupCalculation::ParentsByWeight => {
            call.tell(m::user_primarygroup_warn_option("parents-by-weight"));
        }
        PrimaryGroupCalculation::AllParentsByWeight => {
            call.tell(m::user_primarygroup_warn_option("all-parents-by-weight"));
        }
    }
    let wanted = call.args.get(0)?.to_lowercase();
    let group = call
        .app
        .find_group(&wanted)
        .ok_or_else(|| m::does_not_exist(&wanted))?;
    let everywhere = ContextSet::default();
    call.check_member(&group.name, &everywhere)?;
    call.check_arguments(&[&group.name])?;
    let (name, shown) = (call.name(&edit.now), call.app.group_name(&group));
    let Owner::User(user) = &mut edit.now else {
        return Err(m::command_not_recognised().into());
    };
    if user.stored_primary_group() == group.name {
        return Err(m::user_primarygroup_error_alreadyhas(&name, &shown).into());
    }
    let node = Node::parent(&group.name);
    if !user.has(&node, Equality::IgnoreExpiryTime) {
        call.tell(m::user_primarygroup_error_notmember(&name, &shown));
        user.set_node(node);
    }
    user.set_primary_group(&group.name);
    let said = m::user_primarygroup_success(&name, &shown);
    let words = [
        "parent".into(),
        "switchprimarygroup".into(),
        (&group.name).into(),
    ];
    call.finish(&edit, said, words).await
}

// ---- meta ---------------------------------------------------------------------------------------

fn meta_info(call: &Call, owner: &Owner) -> Outcome {
    call.view(owner)?;
    let name = call.name(owner);
    let resolved = call
        .app
        .with_world(|world| world.resolve(owner.subject(), &Query::EVERYTHING));
    let undo = call.undo();
    let of_kind = |kind: ChatMetaType| {
        let mut nodes: Vec<(i32, &Node)> = resolved
            .iter()
            .filter_map(|node| {
                let (other, priority, _) = node.as_chat_meta()?;
                (other == kind).then_some((priority, node))
            })
            .collect();
        nodes.sort_by_key(|(priority, _)| std::cmp::Reverse(*priority));
        nodes
    };
    let show = |nodes: Vec<(i32, &Node)>, header: Text, none: Text| {
        if nodes.is_empty() {
            return call.tell(none);
        }
        call.tell(header);
        for (_, node) in nodes {
            call.tell(m::meta_entry(node, &name, &undo));
        }
    };
    show(
        of_kind(ChatMetaType::Prefix),
        m::chat_meta_prefix_header(&name),
        m::chat_meta_prefix_none(&name),
    );
    show(
        of_kind(ChatMetaType::Suffix),
        m::chat_meta_suffix_header(&name),
        m::chat_meta_suffix_none(&name),
    );
    let meta = resolved.iter().filter(|node| node.as_meta().is_some());
    show(
        meta.map(|node| (0, node)).collect(),
        m::meta_header(&name),
        m::meta_none(&name),
    );
    Ok(())
}

fn has_meta_key(node: &Node, key: &str) -> bool {
    node.as_meta()
        .is_some_and(|(other, _)| other.eq_ignore_ascii_case(key))
}

fn check_meta(call: &Call, owner: &Owner, key: &str, contexts: &ContextSet) -> Outcome {
    if key.is_empty() {
        return Err(m::invalid_meta_key_empty().into());
    }
    call.check_contexts(contexts)?;
    call.check_owner(owner, contexts)?;
    call.check_arguments(&[key])
}

async fn meta_set(call: &mut Call<'_>, mut edit: Edit<Owner>) -> Outcome {
    call.modify(&edit.now)?;
    let (key, value) = (call.args.get(0)?, call.args.get(1)?);
    let contexts = call.args.contexts(2, call.app);
    check_meta(call, &edit.now, &key, &contexts)?;
    let name = call.name(&edit.now);
    let node = Node::meta(&key, &value).contexts(contexts.clone());
    if edit.now.has(&node, Equality::IgnoreExpiryTimeAndValue) {
        return Err(m::already_has_meta(&name, &key, &value, &contexts).into());
    }
    count_and_remove(&mut edit.now, |node| {
        !node.is_temporary() && has_meta_key(node, &key) && node.contexts == contexts
    });
    edit.now.set_node(node);
    let said = m::set_meta_success(&key, &value, &name, &contexts);
    let words = [
        "meta".into(),
        "set".into(),
        (&key).into(),
        (&value).into(),
        (&contexts).into(),
    ];
    call.finish(&edit, said, words).await
}

async fn meta_set_temp(call: &mut Call<'_>, mut edit: Edit<Owner>) -> Outcome {
    call.modify(&edit.now)?;
    let (key, value) = (call.args.get(0)?, call.args.get(1)?);
    let seconds = call.args.duration(2)?;
    let merge = call.args.take_merge(3, &call.app.config());
    let contexts = call.args.contexts(3, call.app);
    check_meta(call, &edit.now, &key, &contexts)?;
    let name = call.name(&edit.now);
    let node = Node::meta(&key, &value).contexts(contexts.clone());
    count_and_remove(&mut edit.now, |other| {
        other.is_temporary()
            && has_meta_key(other, &key)
            && other.contexts == contexts
            && other.key() != node.key()
    });
    let Some(seconds) = set_temporary(&mut edit.now, node, seconds, merge) else {
        return Err(m::already_has_temp_meta(&name, &key, &value, &contexts).into());
    };
    let said = m::set_meta_temp_success(&key, &value, &name, seconds, &contexts);
    let words = [
        "meta".into(),
        "settemp".into(),
        (&key).into(),
        (&value).into(),
        duration_long(seconds).into(),
        (&contexts).into(),
    ];
    call.finish(&edit, said, words).await
}

async fn meta_unset(call: &mut Call<'_>, mut edit: Edit<Owner>, temporary: bool) -> Outcome {
    call.modify(&edit.now)?;
    let key = call.args.get(0)?;
    let contexts = call.args.contexts(1, call.app);
    check_meta(call, &edit.now, &key, &contexts)?;
    let name = call.name(&edit.now);
    let amount = count_and_remove(&mut edit.now, |node| {
        node.is_temporary() == temporary && has_meta_key(node, &key) && node.contexts == contexts
    });
    let (said, missing, word) = if temporary {
        (
            m::unset_meta_temp_success(&key, &name, &contexts),
            m::doesnt_have_temp_meta(&name, &key, &contexts),
            "unsettemp",
        )
    } else {
        (
            m::unset_meta_success(&key, &name, &contexts),
            m::doesnt_have_meta(&name, &key, &contexts),
            "unset",
        )
    };
    if amount == 0 {
        return Err(missing.into());
    }
    let words = [
        "meta".into(),
        word.into(),
        (&key).into(),
        (&contexts).into(),
    ];
    call.finish(&edit, said, words).await
}

/// `addprefix`, `setsuffix`, `removetempprefix` and all the others
async fn chat_meta(call: &mut Call<'_>, name: &str, edit: Edit<Owner>) -> Outcome {
    call.modify(&edit.now)?;
    let (rest, kind) = match name.strip_suffix("prefix") {
        Some(rest) => (rest, ChatMetaType::Prefix),
        None => (
            name.strip_suffix("suffix").unwrap_or(name),
            ChatMetaType::Suffix,
        ),
    };
    let (what, temporary) = match rest.strip_suffix("temp") {
        Some(what) => (what, true),
        None => (rest, false),
    };
    if what == "remove" {
        remove_chat_meta(call, name, edit, kind, temporary).await
    } else {
        set_chat_meta(call, name, edit, kind, temporary, what == "set").await
    }
}

async fn set_chat_meta(
    call: &mut Call<'_>,
    word: &str,
    mut edit: Edit<Owner>,
    kind: ChatMetaType,
    temporary: bool,
    replace: bool,
) -> Outcome {
    // `set` also works without a priority
    let mut priority = match call.args.number(0) {
        Some(priority) => Some(priority),
        None if replace => None,
        None => Some(call.args.priority(0)?),
    };
    let mut next = usize::from(priority.is_some());
    let value = call.args.get(next)?;
    next += 1;
    let time = if temporary {
        let seconds = call.args.duration(next)?;
        next += 1;
        let merge = call.args.take_merge(next, &call.app.config());
        Some((seconds, merge))
    } else {
        None
    };
    let contexts = call.args.contexts(next, call.app);
    call.check_contexts(&contexts)?;
    call.check_owner(&edit.now, &contexts)?;
    if replace {
        count_and_remove(&mut edit.now, |node| {
            node.as_chat_meta().is_some_and(|(other, ..)| other == kind)
                && node.contexts == contexts
        });
    }
    if priority.is_none() {
        priority = Some(best_priority(call, &edit.now, kind, &contexts));
    }
    let priority = priority.unwrap_or_default();
    let name = call.name(&edit.now);
    let node = Node::chat_meta(kind, priority, &value).contexts(contexts.clone());
    if let Some((seconds, merge)) = time {
        let Some(seconds) = set_temporary(&mut edit.now, node, seconds, merge) else {
            let error = m::already_has_temp_chat_meta(&name, kind, &value, priority, &contexts);
            return Err(error.into());
        };
        let said = m::add_temp_chatmeta_success(&name, kind, &value, priority, seconds, &contexts);
        let words = [
            "meta".into(),
            word.into(),
            priority.into(),
            (&value).into(),
            duration_long(seconds).into(),
            (&contexts).into(),
        ];
        return call.finish(&edit, said, words).await;
    }
    if !edit.now.set_node(node).is_success() {
        return Err(m::already_has_chat_meta(&name, kind, &value, priority, &contexts).into());
    }
    let said = m::add_chatmeta_success(&name, kind, &value, priority, &contexts);
    let words = [
        "meta".into(),
        word.into(),
        priority.into(),
        (&value).into(),
        (&contexts).into(),
    ];
    call.finish(&edit, said, words).await
}

/// One more than what is already there, so that the new one counts
fn best_priority(call: &Call, owner: &Owner, kind: ChatMetaType, contexts: &ContextSet) -> i32 {
    let query = Query::contextual(contexts.clone());
    let meta = call.app.data(owner.subject(), &query).meta;
    let others = match kind {
        ChatMetaType::Prefix => meta.prefixes,
        ChatMetaType::Suffix => meta.suffixes,
    };
    let highest = others.keys().max().copied().unwrap_or(0).saturating_add(1);
    let weight = match owner {
        Owner::Group(group) => call.app.with_world(|world| world.weight(group)),
        Owner::User(_) => None,
    };
    highest.max(weight.unwrap_or(i32::MIN))
}

async fn remove_chat_meta(
    call: &mut Call<'_>,
    word: &str,
    mut edit: Edit<Owner>,
    kind: ChatMetaType,
    temporary: bool,
) -> Outcome {
    let priority = call.args.priority(0)?;
    let value = call.args.find(1).unwrap_or_else(|| "null".to_owned());
    let contexts = call.args.contexts(2, call.app);
    call.check_contexts(&contexts)?;
    call.check_owner(&edit.now, &contexts)?;
    let name = call.name(&edit.now);
    if value.eq_ignore_ascii_case("null") || value == "*" {
        count_and_remove(&mut edit.now, |node| {
            node.as_chat_meta()
                .is_some_and(|(other, at, _)| other == kind && at == priority)
                && node.is_temporary() == temporary
                && node.contexts == contexts
        });
        let said = if temporary {
            m::bulk_remove_temp_chatmeta_success(&name, kind, priority, &contexts)
        } else {
            m::bulk_remove_chatmeta_success(&name, kind, priority, &contexts)
        };
        let words = [
            "meta".into(),
            word.into(),
            priority.into(),
            "*".into(),
            (&contexts).into(),
        ];
        return call.finish(&edit, said, words).await;
    }
    let node = Node::chat_meta(kind, priority, &value).contexts(contexts.clone());
    let result = if temporary {
        unset_temporary(&mut edit.now, node, None).0
    } else {
        edit.now.unset_node(&node)
    };
    if !result.is_success() {
        return Err(if temporary {
            m::does_not_have_temp_chat_meta(&name, kind, &value, priority, &contexts)
        } else {
            m::does_not_have_chat_meta(&name, kind, &value, priority, &contexts)
        }
        .into());
    }
    let said = if temporary {
        m::remove_temp_chatmeta_success(&name, kind, &value, priority, &contexts)
    } else {
        m::remove_chatmeta_success(&name, kind, &value, priority, &contexts)
    };
    let words = [
        "meta".into(),
        word.into(),
        priority.into(),
        (&value).into(),
        (&contexts).into(),
    ];
    call.finish(&edit, said, words).await
}

async fn meta_clear(call: &mut Call<'_>, mut edit: Edit<Owner>) -> Outcome {
    call.modify(&edit.now)?;
    let word = call.args.find(0).unwrap_or_default().to_lowercase();
    let known = match word.as_str() {
        "any" | "all" | "*" => Some("meta_or_chat_meta"),
        "chat" | "chatmeta" => Some("chat_meta"),
        "meta" => Some("meta"),
        "prefix" | "prefixes" => Some("prefix"),
        "suffix" | "suffixes" => Some("suffix"),
        _ => None,
    };
    if known.is_some() {
        call.args.remove_at(0);
    }
    let what = known.unwrap_or("meta_or_chat_meta");
    let contexts = call.args.contexts(0, call.app);
    call.check_contexts(&contexts)?;
    call.check_owner(&edit.now, &contexts)?;
    let amount = count_and_remove(&mut edit.now, |node| {
        let chat = node.as_chat_meta().map(|(kind, ..)| kind);
        let taken = match what {
            "chat_meta" => chat.is_some(),
            "meta" => node.as_meta().is_some(),
            "prefix" => chat == Some(ChatMetaType::Prefix),
            "suffix" => chat == Some(ChatMetaType::Suffix),
            _ => node.is_meta_or_chat_meta(),
        };
        taken && is_in(node, &contexts)
    });
    let said = m::meta_clear_success(&call.name(&edit.now), what, &contexts, amount);
    let words = ["meta".into(), "clear".into(), (&contexts).into()];
    call.finish(&edit, said, words).await
}

// ---- The rest -----------------------------------------------------------------------------------

async fn clear(call: &mut Call<'_>, mut edit: Edit<Owner>) -> Outcome {
    call.modify(&edit.now)?;
    let contexts = call.args.contexts(0, call.app);
    call.check_contexts(&contexts)?;
    call.check_owner(&edit.now, &contexts)?;
    let before = edit.now.nodes().len();
    count_and_remove(&mut edit.now, |node| is_in(node, &contexts));
    edit.now.give_default();
    let amount = before.saturating_sub(edit.now.nodes().len());
    let said = m::clear_success(&call.name(&edit.now), &contexts, amount);
    let words = ["clear".into(), (&contexts).into()];
    call.finish(&edit, said, words).await
}

fn show_tracks(call: &Call, owner: &Owner) -> Outcome {
    call.view(owner)?;
    let name = call.name(owner);
    let own;
    let nodes: Vec<&Node> = match owner {
        Owner::User(user) => user
            .nodes
            .iter()
            .filter(|node| node.value && !node.is_temporary() && node.group_name().is_some())
            .collect(),
        Owner::Group(group) => {
            own = Node::parent(&group.name);
            vec![&own]
        }
    };
    let tracks = call.app.tracks();
    let mut lines = Vec::new();
    for node in nodes {
        let group = node.group_name().unwrap_or_default();
        for track in tracks.iter().filter(|track| track.contains(group)) {
            let path = m::format_track_path_at(&track.groups, group);
            lines.push(m::list_tracks_entry(&track.name, &node.contexts, path));
        }
    }
    if lines.is_empty() {
        return Err(m::list_tracks_empty(&name).into());
    }
    call.tell(m::list_tracks(&name));
    lines.iter().for_each(|line| call.tell(line));
    Ok(())
}

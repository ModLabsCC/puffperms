//! `/lp group NAME …`, `/lp creategroup` and the like.

use super::args::is_name;
use super::user::tell_parents;
use super::{Call, Edit, Outcome, Stop, page_of};
use crate::core::action::Target;
use crate::core::engine::{Query, Subject, is_default_group};
use crate::core::holder::{DEFAULT_GROUP, Group, Holder};
use crate::core::node::{HolderType, Node, NodeKind};
use crate::core::text::text;
use crate::messages as m;

/// Lines of `listgroups` and `listmembers` on one page
const GROUPS_PAGE: usize = 8;
pub const MEMBERS_PAGE: usize = 15;

/// Says whether there is such a command
pub async fn run(
    call: &mut Call<'_>,
    name: &str,
    above: &str,
    edit: &mut Edit<Group>,
) -> Result<bool, Stop> {
    match (above, name) {
        ("", "info") => info(call, &edit.now)?,
        ("", "listmembers") => list_members(call, &edit.now).await?,
        ("", "setweight") => set_weight(call, edit).await?,
        ("", "setdisplayname") => set_display_name(call, edit).await?,
        ("", "rename") => rename(call, &edit.now).await?,
        ("", "clone") => clone(call, &edit.now).await?,
        _ => return Ok(false),
    }
    Ok(true)
}

fn info(call: &Call, group: &Group) -> Outcome {
    call.view(group)?;
    let name = call.app.group_name(group);
    let weight = call.app.with_world(|world| world.weight(group));
    call.tell(m::group_info_general(&group.name, name.plain(), weight));
    tell_parents(call, group.nodes.iter());
    let query = Query::contextual(call.app.static_contexts());
    let meta = call.app.data(Subject::Group(group), &query).meta;
    call.tell(m::info_contextual_data(&m::Contextual {
        contexts: None,
        active: false,
        prefix: meta.prefix.as_deref(),
        suffix: meta.suffix.as_deref(),
        primary_group: None,
        meta: &meta.meta,
    }));
    Ok(())
}

/// A holder in a list, with the node that it is in the list for
pub struct Hit {
    pub name: String,
    pub node: Node,
}

/// Shows one page of users or groups
pub fn tell_hits(call: &Call, mut hits: Vec<Hit>, kind: HolderType, page: usize, show_node: bool) {
    if hits.is_empty() {
        return;
    }
    hits.sort_by(|a, b| {
        a.node
            .compare_with_context(&b.node)
            .then_with(|| a.name.cmp(&b.name))
    });
    let (content, page, pages) = page_of(&hits, page, MEMBERS_PAGE);
    call.tell(match kind {
        HolderType::User => m::search_showing_users(page, pages, hits.len()),
        HolderType::Group => m::search_showing_groups(page, pages, hits.len()),
    });
    for hit in content {
        let undo = call.undo();
        call.tell(m::search_node_entry(
            show_node, &hit.node, &hit.name, kind, &undo,
        ));
    }
}

async fn list_members(call: &mut Call<'_>, group: &Group) -> Outcome {
    call.view(group)?;
    let contexts = call.args.contexts_or_empty(1);
    let config = call.config();
    let takes = |node: &&Node| {
        node.value
            && node.group_name() == Some(&group.name)
            && (contexts.is_empty()
                || node
                    .contexts
                    .is_satisfied_by(&contexts, config.satisfy_mode))
    };
    call.tell(m::search_searching_members(&group.name));
    let users = call.app.storage.users.all_users().await;
    let users = users.map_err(|error| Stop::Failed(error, m::user_load_error()))?;
    let mut found: Vec<Hit> = users
        .iter()
        .flat_map(|user| {
            let hits = user.nodes.iter().filter(takes);
            hits.map(|node| Hit {
                name: user.display_name().to_owned(),
                node: node.clone(),
            })
        })
        .collect();
    if group.name == DEFAULT_GROUP {
        // Nobody writes down who only is in this group
        for user in call
            .app
            .loaded_users()
            .iter()
            .filter(|user| user.is_default())
        {
            found.push(Hit {
                name: user.display_name().to_owned(),
                node: Node::parent(DEFAULT_GROUP),
            });
        }
        call.tell(m::search_result_group_default());
    }
    let groups: Vec<Hit> = call
        .app
        .groups()
        .iter()
        .flat_map(|group| {
            let hits = group.nodes.iter().filter(takes);
            hits.map(|node| Hit {
                name: group.name.clone(),
                node: node.clone(),
            })
            .collect::<Vec<_>>()
        })
        .collect();
    let total = found.len() + groups.len();
    call.tell(m::search_result(total, found.len(), groups.len()));
    let page = call.args.page(0);
    tell_hits(call, found, HolderType::User, page, false);
    tell_hits(call, groups, HolderType::Group, page, false);
    Ok(())
}

async fn set_weight(call: &mut Call<'_>, edit: &mut Edit<Group>) -> Outcome {
    call.modify(&edit.now)?;
    let weight = call.args.priority(0)?;
    edit.now
        .nodes
        .remove_if(|node| matches!(node.kind(), NodeKind::Weight(_)));
    edit.now.set_node(Node::new(&format!("weight.{weight}")));
    call.save_group(&edit.before, &edit.now).await?;
    let name = call.app.group_name(&edit.now);
    call.tell(m::group_set_weight(weight, &name));
    let words = ["setweight".into(), weight.into()];
    call.log(Target::group(&edit.now.name), words);
    Ok(())
}

async fn set_display_name(call: &mut Call<'_>, edit: &mut Edit<Group>) -> Outcome {
    call.modify(&edit.now)?;
    let name = call.args.get(0)?;
    let contexts = call.args.contexts(1, call.app);
    if name.is_empty() {
        return Err(m::invalid_display_name_empty().into());
    }
    let group = &mut edit.now;
    let previous = group
        .nodes
        .iter()
        .filter(|node| node.contexts == contexts)
        .find_map(|node| match node.kind() {
            NodeKind::DisplayName(name) => Some(name.clone()),
            _ => None,
        });
    if previous.is_none() && name == group.name {
        return Err(m::group_set_display_name_doesnt_have(&group.name).into());
    }
    if previous.as_ref() == Some(&name) {
        return Err(m::group_set_display_name_already_has(&group.name, &name).into());
    }
    if let Some(other) = call
        .app
        .find_group(&name)
        .filter(|it| it.name != group.name)
    {
        return Err(m::group_set_display_name_already_in_use(&name, &other.name).into());
    }
    group.nodes.remove_if(|node| {
        matches!(node.kind(), NodeKind::DisplayName(_)) && node.contexts == contexts
    });
    let said = if name == group.name {
        m::group_set_display_name_removed(&group.name, &contexts)
    } else {
        group.set_node(Node::new(&format!("displayname.{name}")).contexts(contexts.clone()));
        m::group_set_display_name(&name, &group.name, &contexts)
    };
    call.save_group(&edit.before, &edit.now).await?;
    call.tell(said);
    let words = ["setdisplayname".into(), (&name).into(), (&contexts).into()];
    call.log(Target::group(&edit.now.name), words);
    Ok(())
}

/// The name of a new group
fn new_name(call: &Call) -> Result<String, Stop> {
    let name = call.args.get(0)?.to_lowercase();
    if is_name(&name) {
        Ok(name)
    } else {
        Err(m::group_invalid_entry(&name).into())
    }
}

fn unused_name(call: &Call) -> Result<String, Stop> {
    let name = new_name(call)?;
    if call.app.group(&name).is_some() {
        return Err(m::already_exists(&name).into());
    }
    Ok(name)
}

/// Changes or removes a group in everybody who is in it
async fn replace_parent(call: &Call<'_>, old: &str, new: Option<&str>) -> Outcome {
    let failed = |error| Stop::Failed(error, m::bulk_update_failure());
    let change = |nodes: &crate::core::holder::NodeMap| {
        let changed: crate::core::holder::NodeMap = nodes
            .iter()
            .filter_map(|node| {
                if node.group_name() != Some(old) {
                    return Some(node.clone());
                }
                let node = node.clone();
                new.map(|new| {
                    Node::parent(new)
                        .value(node.value)
                        .expiry(node.expiry)
                        .contexts(node.contexts)
                })
            })
            .collect();
        (changed != *nodes).then_some(changed)
    };
    for before in call.app.groups() {
        if let Some(nodes) = change(&before.nodes) {
            let now = Group {
                nodes,
                ..before.clone()
            };
            call.app.save_group(&before, &now).await.map_err(failed)?;
        }
    }
    let users = call.app.storage.users.all_users().await.map_err(failed)?;
    for before in users {
        if let Some(nodes) = change(&before.nodes) {
            let mut now = before.clone();
            now.nodes = nodes;
            if before.stored_primary_group() == old
                && let Some(new) = new
            {
                now.set_primary_group(new);
            }
            now.give_default_if_needed();
            call.app.save_user(&before, &now).await.map_err(failed)?;
        }
    }
    Ok(())
}

async fn rename(call: &mut Call<'_>, group: &Group) -> Outcome {
    call.modify(group)?;
    let update_parents = call.args.remove_flag("--update-parent-lists");
    let name = unused_name(call)?;
    let mut new = Group::new(&name);
    new.nodes = group.nodes.clone();
    let result = call.app.save_group(&Group::default(), &new).await;
    result.map_err(|error| Stop::Failed(error, m::create_error(text(&name))))?;
    if !is_default_group(&group.name) {
        delete_from_storage(call, group).await?;
    }
    if update_parents {
        replace_parent(call, &group.name, Some(&name)).await?;
    }
    call.tell(m::rename_success(
        call.app.group_name(group).formatted(),
        call.app.group_name(&new).formatted(),
    ));
    let words = ["rename".into(), (&name).into()];
    call.log(Target::group(&group.name), words);
    Ok(())
}

async fn clone(call: &mut Call<'_>, group: &Group) -> Outcome {
    call.view(group)?;
    let name = new_name(call)?;
    let existing = call.app.group(&name);
    let before = existing.clone().unwrap_or_default();
    let mut new = existing.unwrap_or_else(|| Group::new(&name));
    call.modify(&new)?;
    new.nodes = group.nodes.clone();
    call.save_group(&before, &new).await?;
    call.tell(m::clone_success(
        call.app.group_name(group).formatted(),
        call.app.group_name(&new).formatted(),
    ));
    call.log(Target::group(&name), ["clone".into(), (&group.name).into()]);
    Ok(())
}

pub async fn create(call: &mut Call<'_>) -> Outcome {
    let name = unused_name(call)?;
    let weight = call.args.number(1);
    let display_name = call.args.find(if weight.is_some() { 2 } else { 1 });
    let mut group = Group::new(&name);
    if let Some(weight) = weight {
        group.set_node(Node::new(&format!("weight.{weight}")));
    }
    if let Some(display_name) = display_name.filter(|name| !name.is_empty()) {
        group.set_node(Node::new(&format!("displayname.{display_name}")));
    }
    let result = call.app.save_group(&Group::default(), &group).await;
    result.map_err(|error| Stop::Failed(error, m::create_error(text(&name))))?;
    call.tell(m::create_success(text(&name)));
    call.log(Target::group(&name), ["create".into()]);
    Ok(())
}

async fn delete_from_storage(call: &Call<'_>, group: &Group) -> Outcome {
    let shown = call.app.group_name(group).formatted();
    let result = call.app.delete_group(&group.name).await;
    result.map_err(|error| Stop::Failed(error, m::delete_error(shown)))
}

pub async fn delete(call: &mut Call<'_>) -> Outcome {
    let update_parents = call.args.remove_flag("--update-parent-lists");
    let name = new_name(call)?;
    if is_default_group(&name) {
        return Err(m::delete_group_error_default().into());
    }
    let group = call.app.group(&name).ok_or_else(m::group_load_error)?;
    call.modify(&group)?;
    let shown = call.app.group_name(&group).formatted();
    delete_from_storage(call, &group).await?;
    if update_parents {
        replace_parent(call, &name, None).await?;
    }
    call.tell(m::delete_success(shown));
    call.log(Target::group(&name), ["delete".into()]);
    Ok(())
}

pub fn list(call: &Call) {
    let mut groups: Vec<(i32, Group)> = call.app.with_world(|world| {
        let groups = world.groups.values();
        groups
            .map(|group| (world.weight(group).unwrap_or(0), group.clone()))
            .collect()
    });
    groups.sort_by_key(|(weight, _)| std::cmp::Reverse(*weight));
    let (content, page, pages) = page_of(&groups, call.args.page(0), GROUPS_PAGE);
    call.tell(m::search_showing_groups(page, pages, groups.len()));
    call.tell(m::groups_list());
    let tracks = call.app.tracks();
    for (weight, group) in content {
        let on: Vec<String> = tracks
            .iter()
            .filter(|track| track.contains(&group.name))
            .map(|track| track.name.clone())
            .collect();
        let name = call.app.group_name(group);
        call.tell(m::groups_list_entry(&name, *weight, &on));
    }
}

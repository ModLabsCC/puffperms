//! `/lp track NAME …`, `/lp createtrack` and the like.

use super::args::is_name;
use super::{Call, Outcome, Stop};
use crate::core::action::Target;
use crate::core::holder::Track;
use crate::core::text::text;
use crate::messages as m;

pub async fn run(call: &mut Call<'_>, name: &str, track: Track) -> Outcome {
    match name {
        "info" => {
            call.view_track(&track)?;
            let path = m::format_track_path(&track.groups);
            call.tell(m::track_info(&track.name, path));
            Ok(())
        }
        "append" => append(call, track).await,
        "insert" => insert(call, track).await,
        "remove" => remove(call, track).await,
        "clear" => clear(call, track).await,
        "rename" => rename(call, track).await,
        "clone" => clone(call, track).await,
        _ => Err(m::command_not_recognised().into()),
    }
}

/// A group that exists and is not on the track yet
fn new_group(call: &Call, track: &Track) -> Result<String, Stop> {
    let group = call.find_group(&call.args.group_name(0)?)?;
    if track.contains(&group.name) {
        let name = call.app.group_name(&group);
        return Err(m::track_already_contains(&track.name, &name).into());
    }
    Ok(group.name)
}

fn show_path(call: &Call, track: &Track, group: &str) {
    if track.groups.len() > 1 {
        call.tell(m::track_path_highlighted(&track.groups, group));
    }
}

async fn append(call: &mut Call<'_>, mut track: Track) -> Outcome {
    call.modify_track(&track)?;
    let group = new_group(call, &track)?;
    track.groups.push(group.clone());
    call.save_track(&track).await?;
    call.tell(m::track_append_success(&group, &track.name));
    show_path(call, &track, &group);
    let words = ["append".into(), (&group).into()];
    call.log(Target::track(&track.name), words);
    Ok(())
}

async fn insert(call: &mut Call<'_>, mut track: Track) -> Outcome {
    call.modify_track(&track)?;
    let typed = call.args.get(1)?;
    let position: i32 = typed
        .parse()
        .map_err(|_| m::track_insert_error_number(&typed))?;
    let group = new_group(call, &track)?;
    let at = usize::try_from(position)
        .ok()
        .and_then(|position| position.checked_sub(1))
        .filter(|&at| at <= track.groups.len())
        .ok_or_else(|| m::track_insert_error_invalid_pos(position))?;
    track.groups.insert(at, group.clone());
    call.save_track(&track).await?;
    call.tell(m::track_insert_success(&group, &track.name, position));
    show_path(call, &track, &group);
    let words = ["insert".into(), (&group).into(), position.into()];
    call.log(Target::track(&track.name), words);
    Ok(())
}

async fn remove(call: &mut Call<'_>, mut track: Track) -> Outcome {
    call.modify_track(&track)?;
    let group = call.args.group_name(0)?;
    if !track.contains(&group) {
        return Err(m::track_does_not_contain(&track.name, &group).into());
    }
    track.groups.retain(|other| *other != group);
    call.save_track(&track).await?;
    call.tell(m::track_remove_success(&group, &track.name));
    if track.groups.len() > 1 {
        call.tell(m::track_path(&track.groups));
    }
    let words = ["remove".into(), (&group).into()];
    call.log(Target::track(&track.name), words);
    Ok(())
}

async fn clear(call: &mut Call<'_>, mut track: Track) -> Outcome {
    call.modify_track(&track)?;
    track.groups.clear();
    call.save_track(&track).await?;
    call.tell(m::track_clear(&track.name));
    call.log(Target::track(&track.name), ["clear".into()]);
    Ok(())
}

/// The name of a new track
fn new_name(call: &Call) -> Result<String, Stop> {
    let name = call.args.get(0)?.to_lowercase();
    if is_name(&name) {
        Ok(name)
    } else {
        Err(m::track_invalid_entry(&name).into())
    }
}

fn unused_name(call: &Call) -> Result<String, Stop> {
    let name = new_name(call)?;
    if call.app.track(&name).is_some() {
        return Err(m::already_exists(&name).into());
    }
    Ok(name)
}

async fn delete_from_storage(call: &Call<'_>, name: &str) -> Outcome {
    let result = call.app.delete_track(name).await;
    result.map_err(|error| Stop::Failed(error, m::delete_error(text(name))))
}

async fn create_in_storage(call: &Call<'_>, track: &Track) -> Outcome {
    let result = call.app.save_track(track).await;
    result.map_err(|error| Stop::Failed(error, m::create_error(text(&track.name))))
}

async fn rename(call: &mut Call<'_>, track: Track) -> Outcome {
    call.modify_track(&track)?;
    let new = Track {
        name: unused_name(call)?,
        groups: track.groups,
    };
    create_in_storage(call, &new).await?;
    delete_from_storage(call, &track.name).await?;
    call.tell(m::rename_success(text(&track.name), text(&new.name)));
    let words = ["rename".into(), (&new.name).into()];
    call.log(Target::track(&track.name), words);
    Ok(())
}

async fn clone(call: &mut Call<'_>, track: Track) -> Outcome {
    call.view_track(&track)?;
    let new = Track {
        name: new_name(call)?,
        groups: track.groups,
    };
    call.modify_track(&new)?;
    call.save_track(&new).await?;
    call.tell(m::clone_success(text(&track.name), text(&new.name)));
    let words = ["clone".into(), (&new.name).into()];
    call.log(Target::track(&track.name), words);
    Ok(())
}

pub async fn create(call: &mut Call<'_>) -> Outcome {
    let track = Track {
        name: unused_name(call)?,
        groups: Vec::new(),
    };
    create_in_storage(call, &track).await?;
    call.tell(m::create_success(text(&track.name)));
    call.log(Target::track(&track.name), ["create".into()]);
    Ok(())
}

pub async fn delete(call: &mut Call<'_>) -> Outcome {
    let name = call.args.get(0)?.to_lowercase();
    let track = call.app.track(&name).ok_or_else(m::track_load_error)?;
    call.modify_track(&track)?;
    delete_from_storage(call, &name).await?;
    call.tell(m::delete_success(text(&name)));
    call.log(Target::track(&name), ["delete".into()]);
    Ok(())
}

pub fn list(call: &Call) {
    let names: Vec<String> = call.app.tracks().into_iter().map(|it| it.name).collect();
    call.tell(m::tracks_list(&names));
}

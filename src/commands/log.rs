//! `/lp log …`

use super::{Call, Outcome, Stop, args::is_name};
use crate::app::IGNORE_LOG_NODE;
use crate::core::action::{Action, Filter};
use crate::core::holder::Holder;
use crate::core::node::Node;
use crate::core::text::Text;
use crate::messages as m;

const PAGE: usize = 10;

pub async fn run(call: &mut Call<'_>, name: &str) -> Outcome {
    match name {
        "recent" => recent(call).await,
        "search" => search(call).await,
        "notify" => notify(call).await,
        "userhistory" => {
            let filter = Filter {
                user: Some(call.user_id(&call.args.get(0)?).await?),
                ..Filter::default()
            };
            show(call, filter, page(call, 1), |action, page, pages| {
                m::log_history_user_header(action.target_name(), page, pages)
            })
            .await
        }
        "grouphistory" => {
            let group = call.args.get(0)?.to_lowercase();
            if !is_name(&group) {
                return Err(m::group_invalid_entry(&group).into());
            }
            let filter = Filter {
                group: Some(group),
                ..Filter::default()
            };
            show(call, filter, page(call, 1), |action, page, pages| {
                m::log_history_group_header(action.target_name(), page, pages)
            })
            .await
        }
        "trackhistory" => {
            let track = call.args.get(0)?.to_lowercase();
            if !is_name(&track) {
                return Err(m::track_invalid_entry(&track).into());
            }
            let filter = Filter {
                track: Some(track),
                ..Filter::default()
            };
            show(call, filter, page(call, 1), |action, page, pages| {
                m::log_history_track_header(action.target_name(), page, pages)
            })
            .await
        }
        _ => Err(m::command_not_recognised().into()),
    }
}

fn page(call: &Call, at: usize) -> i32 {
    call.args.number(at).unwrap_or(1)
}

/// Shows one page. The header is made with one of the lines, which knows the right names
async fn show(
    call: &Call<'_>,
    filter: Filter,
    page: i32,
    header: impl Fn(&Action, usize, usize) -> Text,
) -> Outcome {
    let page = usize::try_from(page)
        .ok()
        .filter(|&page| page > 0)
        .ok_or_else(|| m::log_invalid_page_range(1))?;
    let offset = (page - 1).saturating_mul(PAGE);
    let result = call.app.storage.log.log_page(&filter, offset, PAGE).await;
    let (actions, total) = result.map_err(|error| Stop::Failed(error, m::log_load_error()))?;
    if total == 0 {
        return Err(m::log_no_entries().into());
    }
    let pages = total.div_ceil(PAGE);
    let Some(first) = actions.first() else {
        return Err(m::log_invalid_page_range(pages).into());
    };
    call.tell(header(first, page, pages));
    for (index, action) in actions.iter().enumerate() {
        call.tell(m::log_entry(offset + index + 1, action));
    }
    Ok(())
}

async fn recent(call: &mut Call<'_>) -> Outcome {
    if call.args.is_empty() || call.args.number(0).is_some() {
        let header = |_: &Action, page, pages| m::log_recent_header(page, pages);
        return show(call, Filter::default(), page(call, 0), header).await;
    }
    let filter = Filter {
        source: Some(call.user_id(&call.args.get(0)?).await?),
        ..Filter::default()
    };
    show(call, filter, page(call, 1), |action, page, pages| {
        let name = action.source_name();
        let name = name.split('@').next().unwrap_or(name);
        m::log_recent_by_header(name, page, pages)
    })
    .await
}

async fn search(call: &mut Call<'_>) -> Outcome {
    let mut words = call.args.from(0);
    let mut page = 1;
    if words.len() > 1
        && let Some(number) = words.last().and_then(|last| last.parse().ok())
    {
        page = number;
        words.pop();
    }
    let query = words.join(" ");
    let filter = Filter {
        search: Some(query.clone()),
        ..Filter::default()
    };
    show(call, filter, page, |_, page, pages| {
        m::log_search_header(&query, page, pages)
    })
    .await
}

async fn notify(call: &mut Call<'_>) -> Outcome {
    let Some(id) = &call.sender.id else {
        return Err(m::log_notify_console().into());
    };
    let ignores = call.app.ignores_log(id);
    let on = match call.args.find(0).map(|word| word.to_lowercase()).as_deref() {
        None => ignores,
        Some("on") if !ignores => return Err(m::log_notify_already_on().into()),
        Some("off") if ignores => return Err(m::log_notify_already_off().into()),
        Some("on") => true,
        Some("off") => false,
        Some(_) => return Err(m::log_notify_unknown().into()),
    };
    let before = call.load_user(id).await?;
    let mut user = before.clone();
    user.nodes
        .remove_if(|node| node.key() == IGNORE_LOG_NODE && node.contexts.is_empty());
    if !on {
        user.set_node(Node::new(IGNORE_LOG_NODE));
    }
    call.save_user(&before, &user).await?;
    call.tell(if on {
        m::log_notify_toggle_on()
    } else {
        m::log_notify_toggle_off()
    });
    Ok(())
}

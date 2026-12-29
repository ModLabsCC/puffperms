//! The messages of LuckPerms, with the same words and colours.
//!
//! Written by a converter from `Message.java` of LuckPerms (MIT, see LICENSE). The ones that need
//! more than plain text are in `mod.rs`.

use super::*;

pub fn view_available_commands_prompt(label: &str) -> Text {
    prefixed(
        tr("commandsystem.available-commands")
            .color(DARK_AQUA)
            .args([text(format!("/{} help", label)).color(GREEN)])
            .append(text(".")),
    )
}

pub fn no_permission_for_subcommands() -> Text {
    prefixed(
        tr("commandsystem.no-permission-subcommands")
            .color(DARK_AQUA)
            .append(text(".")),
    )
}

pub fn already_executing_command() -> Text {
    prefixed(tr("commandsystem.already-executing-command").color(GRAY))
}

pub fn commands_disabled() -> Text {
    prefixed(
        tr("commandsystem.commands-disabled")
            .color(DARK_AQUA)
            .append(text(".")),
    )
}

pub fn loading_database_error() -> Text {
    prefixed(
        tr("login.loading-database-error")
            .color(RED)
            .append(text("."))
            .append(text(" "))
            .append(tr("login.try-again"))
            .append(text("."))
            .append(text(" "))
            .append(tr("login.server-admin-check-console-errors"))
            .append(text(".")),
    )
}

pub fn loading_state_error() -> Text {
    prefixed(
        tr("login.data-not-loaded-at-pre")
            .color(RED)
            .append(text(" - "))
            .append(tr("login.unable-to-continue"))
            .append(text("."))
            .append(text(" "))
            .append(tr("login.try-again"))
            .append(text("."))
            .append(text(" "))
            .append(tr("login.server-admin-check-console-errors"))
            .append(text(".")),
    )
}

pub fn loading_state_error_cb_offline_mode() -> Text {
    prefixed(
        tr("login.data-not-loaded-at-pre")
            .color(RED)
            .append(text(" - "))
            .append(tr("login.craftbukkit-offline-mode-error"))
            .append(text("."))
            .append(text(" "))
            .append(tr("login.server-admin-check-console-info"))
            .append(text(".")),
    )
}

pub fn loading_setup_error() -> Text {
    prefixed(
        tr("login.unexpected-error")
            .color(RED)
            .append(text("."))
            .append(text(" "))
            .append(tr("login.try-again"))
            .append(text(".")),
    )
}

pub fn op_disabled() -> Text {
    prefixed(tr("opsystem.disabled").color(AQUA).append(text(".")))
}

pub fn op_disabled_sponge() -> Text {
    prefixed(
        tr("opsystem.sponge-warning")
            .color(DARK_GREEN)
            .append(text(".")),
    )
}

pub fn verbose_log_permission(target: &str, permission: &str, result: Tristate) -> Text {
    prefixed(
        empty()
            .append(tr("logs.verbose-prefix").color(DARK_AQUA))
            .append(text(" "))
            .append(text(">").color(DARK_AQUA).bold())
            .append(text(" "))
            .append(text(target).color(GREEN))
            .append(text(" - ").color(GRAY))
            .append(text(permission).color(GREEN))
            .append(text(" - ").color(GRAY))
            .append(format_tristate(result)),
    )
}

pub fn verbose_log_meta(target: &str, meta_key: &str, result: &str) -> Text {
    prefixed(
        empty()
            .append(tr("logs.verbose-prefix").color(DARK_AQUA))
            .append(text(" "))
            .append(text(">").color(DARK_AQUA).bold())
            .append(text(" "))
            .append(text(target).color(GREEN))
            .append(text(" - ").color(GRAY))
            .append(text("meta: ").color(AQUA))
            .append(text(meta_key).color(GREEN))
            .append(text(" - ").color(GRAY))
            .append(text(result).color(GRAY)),
    )
}

pub fn verbose_log_hover_type(kind: &str) -> Text {
    tr("logs.verbose.hover.type-key")
        .color(GREEN)
        .append(text(": "))
        .append(text(kind).color(DARK_GREEN))
}

pub fn verbose_log_hover_origin(origin: &str) -> Text {
    tr("logs.verbose.hover.origin-key")
        .color(AQUA)
        .append(text(": "))
        .append(text(origin).color(DARK_GREEN))
}

pub fn verbose_log_hover_context(set: &ContextSet) -> Text {
    tr("logs.verbose.hover.context-key")
        .color(AQUA)
        .append(text(": "))
        .append(format_context_set(set))
}

pub fn verbose_log_hover_thread(thread_name: &str) -> Text {
    tr("logs.verbose.hover.thread-key")
        .color(AQUA)
        .append(text(": "))
        .append(text(thread_name).color(WHITE))
}

pub fn verbose_log_hover_trace_title() -> Text {
    tr("logs.verbose.hover.trace-key")
        .color(AQUA)
        .append(text(":"))
}

pub fn verbose_log_hover_trace_content(content: &str) -> Text {
    text(content).color(GRAY)
}

pub fn verbose_log_hover_trace_overflow(overflow: impl ToString) -> Text {
    text("... ")
        .color(WHITE)
        .append(tr("logs.verbose.hover.overflow").args([text(overflow)]))
}

pub fn verbose_log_hover_processor(processor: &str) -> Text {
    tr("logs.verbose.hover.processor-key")
        .color(AQUA)
        .append(text(": "))
        .append(text(processor).color(DARK_GREEN))
}

pub fn verbose_notification_rate_limited() -> Text {
    prefixed(
        empty()
            .append(tr("logs.verbose-prefix").color(DARK_AQUA))
            .append(text(" "))
            .append(text(">").color(DARK_AQUA).bold())
            .append(text(" "))
            .append(
                tr("logs.verbose.rate-limit-exceeded")
                    .color(RED)
                    .args([text("/lp verbose upload")
                        .color(GRAY)
                        .run_command("/lp verbose upload")])
                    .append(text(".")),
            ),
    )
}

pub fn export_log(msg: &str) -> Text {
    prefixed(
        empty()
            .append(tr("logs.export-prefix").color(DARK_AQUA))
            .append(text(" "))
            .append(text(">").color(DARK_AQUA).bold())
            .append(text(" "))
            .append(text(msg).color(WHITE)),
    )
}

pub fn export_log_progress(msg: &str) -> Text {
    prefixed(
        empty()
            .append(tr("logs.export-prefix").color(DARK_AQUA))
            .append(text(" "))
            .append(text(">").color(DARK_AQUA).bold())
            .append(text(" "))
            .append(text(msg).color(GRAY)),
    )
}

pub fn command_not_recognised() -> Text {
    prefixed(
        tr("commandsystem.command-not-recognised")
            .color(RED)
            .append(text(".")),
    )
}

pub fn command_no_permission() -> Text {
    prefixed(tr("commandsystem.no-permission").color(RED))
}

pub fn main_command_usage_header(name: &str, usage: &str) -> Text {
    prefixed(
        empty()
            .color(AQUA)
            .append(text(name))
            .append(text(" "))
            .append(tr("commandsystem.usage.sub-commands-header"))
            .append(text(": "))
            .append(
                empty()
                    .color(GRAY)
                    .append(text("("))
                    .append(text(usage))
                    .append(text(" ..."))
                    .append(text(")")),
            ),
    )
}

pub fn command_usage_detailed_header(name: &str, usage: Text) -> Text {
    lines([
        prefixed(
            empty()
                .append(
                    tr("commandsystem.usage.usage-header")
                        .color(DARK_AQUA)
                        .bold(),
                )
                .append(text(" - ").color(DARK_AQUA))
                .append(text(name).color(AQUA)),
        ),
        prefixed(
            empty()
                .append(text(">").color(AQUA))
                .append(text(" "))
                .append(empty().color(GRAY).append(usage)),
        ),
    ])
}

pub fn command_usage_detailed_args_header() -> Text {
    prefixed(
        tr("commandsystem.usage.arguments-header")
            .color(DARK_AQUA)
            .append(text(":")),
    )
}

pub fn command_usage_detailed_arg(arg: Text, usage: Text) -> Text {
    prefixed(
        empty()
            .append(text("-").color(AQUA))
            .append(text(" "))
            .append(arg)
            .append(text(" -> ").color(DARK_AQUA))
            .append(empty().color(GRAY).append(usage)),
    )
}

pub fn required_argument(name: &str) -> Text {
    empty()
        .color(DARK_GRAY)
        .append(text("<"))
        .append(text(name).color(GRAY))
        .append(text(">"))
}

pub fn optional_argument(name: &str) -> Text {
    empty()
        .color(DARK_GRAY)
        .append(text("["))
        .append(text(name).color(GRAY))
        .append(text("]"))
}

pub fn user_not_online(id: &str) -> Text {
    prefixed(
        tr("command.misc.loading.error.user-not-online")
            .color(GREEN)
            .args([text(id).color(AQUA)])
            .append(text(".")),
    )
}

pub fn user_not_found(id: &str) -> Text {
    prefixed(
        tr("command.misc.loading.error.user-not-found")
            .color(RED)
            .args([text(id).color(DARK_RED)])
            .append(text(".")),
    )
}

pub fn group_not_found(id: &str) -> Text {
    prefixed(
        tr("command.misc.loading.error.group-not-found")
            .color(RED)
            .args([text(id).color(DARK_RED)])
            .append(text(".")),
    )
}

pub fn track_not_found(id: &str) -> Text {
    prefixed(
        tr("command.misc.loading.error.track-not-found")
            .color(RED)
            .args([text(id).color(DARK_RED)])
            .append(text(".")),
    )
}

pub fn user_save_error(user: &HolderName) -> Text {
    prefixed(
        tr("command.misc.loading.error.user-save-error")
            .color(RED)
            .args([empty().color(DARK_RED).append(user.formatted())])
            .append(text(".")),
    )
}

pub fn group_save_error(group: &HolderName) -> Text {
    prefixed(
        tr("command.misc.loading.error.group-save-error")
            .color(RED)
            .args([empty().color(DARK_RED).append(group.formatted())])
            .append(text(".")),
    )
}

pub fn track_save_error(id: &str) -> Text {
    prefixed(
        tr("command.misc.loading.error.track-save-error")
            .color(RED)
            .args([text(id).color(DARK_RED)])
            .append(text(".")),
    )
}

pub fn user_invalid_entry(invalid: &str) -> Text {
    prefixed(
        tr("command.misc.loading.error.user-invalid")
            .color(RED)
            .args([text(invalid).color(DARK_RED)])
            .append(text(".")),
    )
}

pub fn group_invalid_entry(invalid: &str) -> Text {
    prefixed(
        tr("command.misc.loading.error.group-invalid")
            .color(RED)
            .args([text(invalid).color(DARK_RED)])
            .append(text(".")),
    )
}

pub fn track_invalid_entry(invalid: &str) -> Text {
    prefixed(
        tr("command.misc.loading.error.track-invalid")
            .color(RED)
            .args([text(invalid).color(DARK_RED)])
            .append(text(".")),
    )
}

pub fn verbose_invalid_filter(invalid: &str, error: &str) -> Text {
    prefixed(
        tr("command.verbose.invalid-filter")
            .color(RED)
            .args([text(invalid).color(DARK_RED)])
            .append(text("."))
            .append(text(" "))
            .append(
                empty()
                    .color(GRAY)
                    .append(text("("))
                    .append(text(error))
                    .append(text(")")),
            ),
    )
}

pub fn verbose_on() -> Text {
    prefixed(
        tr("command.verbose.enabled")
            .color(AQUA)
            .args([
                tr("command.verbose.enabled-term").color(GREEN),
                tr("command.verbose.query-any").color(GREEN),
            ])
            .append(text(".")),
    )
}

pub fn verbose_on_query(query: &str) -> Text {
    prefixed(
        tr("command.verbose.enabled")
            .color(AQUA)
            .args([
                tr("command.verbose.enabled-term").color(GREEN),
                text(query).color(GREEN),
            ])
            .append(text(".")),
    )
}

pub fn verbose_on_command(user: &str, command: &str) -> Text {
    prefixed(
        tr("command.verbose.command-exec")
            .color(AQUA)
            .args([text(user).color(GREEN), text(command).color(GREEN)])
            .append(text(".")),
    )
}

pub fn verbose_off() -> Text {
    prefixed(
        tr("command.verbose.off")
            .color(AQUA)
            .args([tr("command.verbose.disabled-term").color(RED)])
            .append(text(".")),
    )
}

pub fn verbose_off_command() -> Text {
    prefixed(
        tr("command.verbose.command-exec-complete")
            .color(AQUA)
            .append(text(".")),
    )
}

pub fn verbose_off_command_no_checks() -> Text {
    lines([
        prefixed(
            tr("command.verbose.command.no-checks")
                .color(AQUA)
                .append(text(".")),
        ),
        prefixed(
            empty()
                .color(GRAY)
                .append(tr("command.verbose.command.possibly-async"))
                .append(text("."))
                .append(text(" "))
                .append(tr("command.verbose.command.try-again-manually"))
                .append(text(".")),
        ),
    ])
}

pub fn verbose_recording_on() -> Text {
    prefixed(
        tr("command.verbose.enabled-recording")
            .color(AQUA)
            .args([
                tr("command.verbose.enabled-term").color(GREEN),
                tr("command.verbose.query-any").color(GREEN),
            ])
            .append(text(".")),
    )
}

pub fn verbose_recording_on_query(query: &str) -> Text {
    prefixed(
        tr("command.verbose.enabled-recording")
            .color(AQUA)
            .args([
                tr("command.verbose.enabled-term").color(GREEN),
                text(query).color(GREEN),
            ])
            .append(text(".")),
    )
}

pub fn verbose_upload_start() -> Text {
    prefixed(
        tr("command.verbose.uploading")
            .color(AQUA)
            .args([tr("command.verbose.disabled-term").color(RED)]),
    )
}

pub fn verbose_results_url(url: &str) -> Text {
    lines([
        prefixed(tr("command.verbose.url").color(GREEN).append(text(":"))),
        text(url).color(AQUA).open_url(url),
    ])
}

pub fn tree_upload_start() -> Text {
    prefixed(tr("command.tree.start").color(AQUA))
}

pub fn tree_empty() -> Text {
    prefixed(tr("command.tree.empty").color(RED).append(text(".")))
}

pub fn tree_url(url: &str) -> Text {
    lines([
        prefixed(tr("command.tree.url").color(GREEN).append(text(":"))),
        text(url).color(AQUA).open_url(url),
    ])
}

pub fn generic_http_request_failure(code: impl ToString, message: &str) -> Text {
    prefixed(
        empty()
            .color(RED)
            .append(tr("command.misc.webapp-unable-to-communicate"))
            .append(text("."))
            .append(text(" "))
            .append(
                empty()
                    .append(text("("))
                    .append(tr("command.misc.response-code-key"))
                    .append(text(" "))
                    .append(text(code))
                    .append(text(", "))
                    .append(tr("command.misc.error-message-key"))
                    .append(text("='"))
                    .append(text(message))
                    .append(text("'"))
                    .append(text(")")),
            ),
    )
}

pub fn generic_http_unknown_failure() -> Text {
    prefixed(
        empty()
            .color(RED)
            .append(tr("command.misc.webapp-unable-to-communicate"))
            .append(text("."))
            .append(text(" "))
            .append(tr("command.misc.check-console-for-errors"))
            .append(text(".")),
    )
}

pub fn search_searching(search_query: &str) -> Text {
    prefixed(
        tr("command.search.searching.permission")
            .color(GREEN)
            .args([text(format!("permissions {}", search_query)).color(AQUA)])
            .append(text("...")),
    )
}

pub fn search_searching_members(group: &str) -> Text {
    prefixed(
        tr("command.search.searching.inherit")
            .color(GREEN)
            .args([text(group).color(AQUA)])
            .append(text("...")),
    )
}

pub fn search_result_group_default() -> Text {
    prefixed(tr("command.search.result.default-notice").color(GRAY))
}

pub fn search_result(entries: impl ToString, users: impl ToString, groups: impl ToString) -> Text {
    prefixed(
        tr("command.search.result")
            .color(GREEN)
            .args([
                text(entries).color(AQUA),
                text(users).color(AQUA),
                text(groups).color(AQUA),
            ])
            .append(text(".")),
    )
}

pub fn search_showing_users(
    page: impl ToString,
    total_pages: impl ToString,
    total_entries: impl ToString,
) -> Text {
    prefixed(
        empty()
            .color(AQUA)
            .append(tr("command.search.showing-users"))
            .append(text(":"))
            .append(text("    "))
            .append(
                empty()
                    .color(GRAY)
                    .append(text("("))
                    .append(
                        tr("command.misc.page")
                            .args([text(page).color(WHITE), text(total_pages).color(WHITE)]),
                    )
                    .append(text(" - "))
                    .append(
                        tr("command.misc.page-entries").args([text(total_entries).color(WHITE)]),
                    )
                    .append(text(")")),
            ),
    )
}

pub fn search_showing_groups(
    page: impl ToString,
    total_pages: impl ToString,
    total_entries: impl ToString,
) -> Text {
    prefixed(
        empty()
            .color(AQUA)
            .append(tr("command.search.showing-groups"))
            .append(text(":"))
            .append(text("    "))
            .append(
                empty()
                    .color(GRAY)
                    .append(text("("))
                    .append(
                        tr("command.misc.page")
                            .args([text(page).color(WHITE), text(total_pages).color(WHITE)]),
                    )
                    .append(text(" - "))
                    .append(
                        tr("command.misc.page-entries").args([text(total_entries).color(WHITE)]),
                    )
                    .append(text(")")),
            ),
    )
}

pub fn apply_edits_session_unknown(code: &str, label: &str) -> Text {
    lines([
        prefixed(tr("command.editor.apply-edits.unknown-session").color(DARK_RED)),
        prefixed(
            tr("command.editor.apply-edits.right-server-question")
                .color(RED)
                .args([text(format!("/{} applyedits", label))]),
        ),
        prefixed(
            tr("command.editor.apply-edits.bypass-warning")
                .color(RED)
                .append(text(": "))
                .append(text(format!("/{} applyedits {} --force", label, code)).color(DARK_RED)),
        ),
    ])
}

pub fn apply_edits_session_applied_already(code: &str, label: &str) -> Text {
    lines([
        prefixed(tr("command.editor.apply-edits.already-applied").color(DARK_RED)),
        prefixed(
            tr("command.editor.apply-edits.how-to-avoid-conflicts")
                .color(RED)
                .append(text(".")),
        ),
        prefixed(
            tr("command.editor.apply-edits.bypass-warning")
                .color(RED)
                .append(text(": "))
                .append(text(format!("/{} applyedits {} --force", label, code))),
        ),
    ])
}

pub fn apply_edits_invalid_code(code: &str) -> Text {
    prefixed(
        empty()
            .color(RED)
            .append(tr("command.misc.invalid-code"))
            .append(text("."))
            .append(text(" "))
            .append(
                empty()
                    .color(GRAY)
                    .append(text("("))
                    .append(text(code))
                    .append(text(")")),
            ),
    )
}

pub fn apply_edits_unable_to_read(invalid: &str) -> Text {
    prefixed(
        tr("command.editor.apply-edits.unable-to-read")
            .color(RED)
            .append(text("."))
            .append(text(" "))
            .append(
                empty()
                    .color(GRAY)
                    .append(text("("))
                    .append(text(invalid))
                    .append(text(")")),
            ),
    )
}

pub fn apply_edits_unknown_type(invalid: &str) -> Text {
    prefixed(
        tr("command.editor.apply-edits.unknown-type")
            .color(RED)
            .append(text("."))
            .append(text(" "))
            .append(
                empty()
                    .color(GRAY)
                    .append(text("("))
                    .append(text(invalid))
                    .append(text(")")),
            ),
    )
}

pub fn apply_edits_target_user_not_uuid(target: &str) -> Text {
    prefixed(
        tr("command.misc.loading.error.user-not-uuid")
            .color(RED)
            .args([text(target).color(DARK_RED)])
            .append(text(".")),
    )
}

pub fn apply_edits_target_user_unable_to_load(target: &str) -> Text {
    prefixed(
        tr("command.misc.loading.error.user-specific")
            .color(RED)
            .args([text(target).color(DARK_RED)])
            .append(text(".")),
    )
}

pub fn apply_edits_target_no_changes_present() -> Text {
    prefixed(
        tr("command.editor.apply-edits.no-changes")
            .color(GREEN)
            .append(text(".")),
    )
}

pub fn apply_edits_success(kind: &str, name: Text) -> Text {
    prefixed(
        tr("command.editor.apply-edits.success")
            .color(GREEN)
            .args([text(kind), empty().color(AQUA).append(name)])
            .append(text(".")),
    )
}

pub fn apply_edits_diff_added(node: &Node) -> Text {
    empty()
        .append(text("+").color(GREEN))
        .append(text("  "))
        .append(apply_edit_node(node))
}

pub fn apply_edits_diff_removed(node: &Node) -> Text {
    empty()
        .append(text("-").color(RED))
        .append(text("  "))
        .append(apply_edit_node(node))
}

pub fn apply_edits_track_after(groups: &[String]) -> Text {
    empty()
        .append(text("+").color(GREEN))
        .append(text("  "))
        .append(format_track_path(groups))
}

pub fn apply_edits_track_before(groups: &[String]) -> Text {
    empty()
        .append(text("-").color(RED))
        .append(text("  "))
        .append(format_track_path(groups))
}

pub fn editor_no_match() -> Text {
    prefixed(tr("command.editor.no-match").color(RED).append(text(".")))
}

pub fn editor_start() -> Text {
    prefixed(tr("command.editor.start").color(GRAY))
}

pub fn editor_url(url: &str) -> Text {
    lines([
        prefixed(tr("command.editor.url").color(GREEN).append(text(":"))),
        text(url).color(AQUA).open_url(url),
    ])
}

pub fn editor_socket_connected() -> Text {
    prefixed(
        tr("command.editor.socket.connected")
            .color(AQUA)
            .append(text(".")),
    )
}

pub fn editor_socket_reconnected() -> Text {
    prefixed(
        tr("command.editor.socket.reconnected")
            .color(GRAY)
            .append(text(".")),
    )
}

pub fn editor_socket_changes_received() -> Text {
    prefixed(
        tr("command.editor.socket.changes-received")
            .color(GRAY)
            .append(text(".")),
    )
}

pub fn editor_socket_trust_success() -> Text {
    lines([
        prefixed(
            tr("command.editor.socket.trust.success")
                .color(GREEN)
                .append(text(".")),
        ),
        prefixed(
            tr("command.editor.socket.trust.futureinfo")
                .color(GRAY)
                .append(text(".")),
        ),
        prefixed(tr("command.editor.socket.trust.connecting").color(GRAY)),
    ])
}

pub fn editor_socket_trust_failure() -> Text {
    prefixed(
        tr("command.editor.socket.trust.failure")
            .color(RED)
            .append(text(".")),
    )
}

pub fn editor_http_request_failure(code: impl ToString, message: &str) -> Text {
    prefixed(
        empty()
            .color(RED)
            .append(tr("command.editor.unable-to-communicate"))
            .append(text("."))
            .append(text(" "))
            .append(
                empty()
                    .append(text("("))
                    .append(tr("command.misc.response-code-key"))
                    .append(text(" "))
                    .append(text(code))
                    .append(text(", "))
                    .append(tr("command.misc.error-message-key"))
                    .append(text("='"))
                    .append(text(message))
                    .append(text("'"))
                    .append(text(")")),
            ),
    )
}

pub fn editor_http_unknown_failure() -> Text {
    prefixed(
        empty()
            .color(RED)
            .append(tr("command.editor.unable-to-communicate"))
            .append(text("."))
            .append(text(" "))
            .append(tr("command.misc.check-console-for-errors"))
            .append(text(".")),
    )
}

pub fn create_success(name: Text) -> Text {
    prefixed(
        tr("command.generic.create.success")
            .color(GREEN)
            .args([empty().color(AQUA).append(name)])
            .append(text(".")),
    )
}

pub fn delete_success(name: Text) -> Text {
    prefixed(
        tr("command.generic.delete.success")
            .color(GREEN)
            .args([empty().color(AQUA).append(name)])
            .append(text(".")),
    )
}

pub fn rename_success(from: Text, to: Text) -> Text {
    prefixed(
        tr("command.generic.rename.success")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(from),
                empty().color(AQUA).append(to),
            ])
            .append(text(".")),
    )
}

pub fn clone_success(from: Text, to: Text) -> Text {
    prefixed(
        tr("command.generic.clone.success")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(from),
                empty().color(AQUA).append(to),
            ])
            .append(text(".")),
    )
}

pub fn already_inherits(holder: &HolderName, group: &HolderName, context: &ContextSet) -> Text {
    prefixed(
        tr("command.generic.parent.already-inherits")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                empty().color(AQUA).append(group.formatted()),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn does_not_inherit(holder: &HolderName, group: Text, context: &ContextSet) -> Text {
    prefixed(
        tr("command.generic.parent.doesnt-inherit")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                empty().color(AQUA).append(group),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn already_temp_inherits(
    holder: &HolderName,
    group: &HolderName,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.generic.parent.already-temp-inherits")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                empty().color(AQUA).append(group.formatted()),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn does_not_temp_inherit(holder: &HolderName, group: Text, context: &ContextSet) -> Text {
    prefixed(
        tr("command.generic.parent.doesnt-temp-inherit")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                empty().color(AQUA).append(group),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn track_already_contains(track: &str, group: &HolderName) -> Text {
    prefixed(
        tr("command.track.already-contains")
            .color(GREEN)
            .args([
                text(track).color(AQUA),
                empty().color(AQUA).append(group.formatted()),
            ])
            .append(text(".")),
    )
}

pub fn track_does_not_contain(track: &str, group: &str) -> Text {
    prefixed(
        tr("command.track.doesnt-contain")
            .color(GREEN)
            .args([text(track).color(AQUA), text(group).color(AQUA)])
            .append(text(".")),
    )
}

pub fn track_ambiguous_call(user: &HolderName) -> Text {
    prefixed(
        tr("command.track.error-multiple-groups")
            .color(RED)
            .args([empty().color(DARK_RED).append(user.formatted())])
            .append(text("."))
            .append(text(" "))
            .append(tr("command.track.error-ambiguous"))
            .append(text(".")),
    )
}

pub fn already_exists(name: &str) -> Text {
    prefixed(
        tr("command.generic.create.error-already-exists")
            .color(RED)
            .args([text(name).color(DARK_RED)])
            .append(text(".")),
    )
}

pub fn does_not_exist(name: &str) -> Text {
    prefixed(
        tr("command.generic.delete.error-doesnt-exist")
            .color(RED)
            .args([text(name).color(DARK_RED)])
            .append(text(".")),
    )
}

pub fn user_load_error() -> Text {
    prefixed(
        tr("command.misc.loading.error.unexpected")
            .color(RED)
            .append(text("."))
            .append(text(" "))
            .append(tr("command.misc.loading.error.user"))
            .append(text(".")),
    )
}

pub fn group_load_error() -> Text {
    prefixed(
        tr("command.misc.loading.error.unexpected")
            .color(RED)
            .append(text("."))
            .append(text(" "))
            .append(tr("command.misc.loading.error.group"))
            .append(text(".")),
    )
}

pub fn groups_load_error() -> Text {
    prefixed(
        tr("command.misc.loading.error.unexpected")
            .color(RED)
            .append(text("."))
            .append(text(" "))
            .append(tr("command.misc.loading.error.all-groups"))
            .append(text(".")),
    )
}

pub fn track_load_error() -> Text {
    prefixed(
        tr("command.misc.loading.error.unexpected")
            .color(RED)
            .append(text("."))
            .append(text(" "))
            .append(tr("command.misc.loading.error.track"))
            .append(text(".")),
    )
}

pub fn tracks_load_error() -> Text {
    prefixed(
        tr("command.misc.loading.error.unexpected")
            .color(RED)
            .append(text("."))
            .append(text(" "))
            .append(tr("command.misc.loading.error.all-tracks"))
            .append(text(".")),
    )
}

pub fn track_empty(name: &str) -> Text {
    prefixed(
        tr("command.track.error-empty")
            .color(RED)
            .args([text(name).color(DARK_RED)])
            .append(text(".")),
    )
}

pub fn update_task_request() -> Text {
    prefixed(
        tr("command.update-task.request")
            .color(AQUA)
            .append(text(".")),
    )
}

pub fn update_task_complete() -> Text {
    prefixed(
        tr("command.update-task.complete")
            .color(GREEN)
            .append(text(".")),
    )
}

pub fn update_task_complete_network() -> Text {
    prefixed(
        tr("command.update-task.complete")
            .color(GREEN)
            .append(text("."))
            .append(text(" "))
            .append(tr("command.update-task.push.attempting"))
            .append(text(".")),
    )
}

pub fn update_task_push_success(service_name: &str) -> Text {
    prefixed(
        tr("command.update-task.push.complete")
            .color(GREEN)
            .args([text(format!("{} Messaging", service_name)).color(AQUA)])
            .append(text(".")),
    )
}

pub fn update_task_push_failure() -> Text {
    prefixed(
        tr("command.update-task.push.error")
            .color(RED)
            .append(text(".")),
    )
}

pub fn update_task_push_failure_not_setup() -> Text {
    prefixed(
        tr("command.update-task.push.error-not-setup")
            .color(RED)
            .append(text(".")),
    )
}

pub fn reload_config_success() -> Text {
    prefixed(
        tr("command.reload-config.success")
            .color(GREEN)
            .append(text("."))
            .append(text(" "))
            .append(
                empty()
                    .color(GRAY)
                    .append(text("("))
                    .append(tr("command.reload-config.restart-note"))
                    .append(text(")")),
            ),
    )
}

pub fn create_error(name: Text) -> Text {
    prefixed(
        tr("command.generic.create.error")
            .color(RED)
            .args([empty().color(DARK_RED).append(name)])
            .append(text(".")),
    )
}

pub fn delete_error(name: Text) -> Text {
    prefixed(
        tr("command.generic.delete.error")
            .color(RED)
            .args([empty().color(DARK_RED).append(name)])
            .append(text(".")),
    )
}

pub fn delete_group_error_default() -> Text {
    prefixed(
        tr("command.group.delete.not-default")
            .color(RED)
            .append(text(".")),
    )
}

pub fn groups_list() -> Text {
    prefixed(
        tr("command.group.list.title")
            .color(GREEN)
            .append(text(": "))
            .append(text("(name, weight, tracks)").color(GRAY)),
    )
}

pub fn tracks_list(list: &[String]) -> Text {
    prefixed(
        tr("command.track.list.title")
            .color(GREEN)
            .append(text(": "))
            .append(format_string_list(list)),
    )
}

pub fn permission_info(
    holder: &HolderName,
    page: impl ToString,
    total_pages: impl ToString,
    total_entries: impl ToString,
) -> Text {
    prefixed(
        empty()
            .color(AQUA)
            .append(tr("command.generic.permission.info.title").args([holder.formatted()]))
            .append(text(":"))
            .append(text("  "))
            .append(
                empty()
                    .color(GRAY)
                    .append(text("("))
                    .append(
                        tr("command.misc.page")
                            .args([text(page).color(WHITE), text(total_pages).color(WHITE)]),
                    )
                    .append(text(" - "))
                    .append(
                        tr("command.misc.page-entries").args([text(total_entries).color(WHITE)]),
                    )
                    .append(text(")")),
            ),
    )
}

pub fn permission_info_no_data(holder: &HolderName) -> Text {
    prefixed(
        tr("command.generic.permission.info.empty")
            .color(GREEN)
            .args([empty().color(AQUA).append(holder.formatted())])
            .append(text(".")),
    )
}

pub fn parent_info(
    holder: &HolderName,
    page: impl ToString,
    total_pages: impl ToString,
    total_entries: impl ToString,
) -> Text {
    prefixed(
        empty()
            .color(AQUA)
            .append(tr("command.generic.parent.info.title").args([holder.formatted()]))
            .append(text(":"))
            .append(text("  "))
            .append(
                empty()
                    .color(GRAY)
                    .append(text("("))
                    .append(
                        tr("command.misc.page")
                            .args([text(page).color(WHITE), text(total_pages).color(WHITE)]),
                    )
                    .append(text(" - "))
                    .append(
                        tr("command.misc.page-entries").args([text(total_entries).color(WHITE)]),
                    )
                    .append(text(")")),
            ),
    )
}

pub fn parent_info_no_data(holder: &HolderName) -> Text {
    prefixed(
        tr("command.generic.parent.info.empty")
            .color(GREEN)
            .args([empty().color(AQUA).append(holder.formatted())])
            .append(text(".")),
    )
}

pub fn list_tracks(holder: &HolderName) -> Text {
    prefixed(
        tr("command.generic.show-tracks.title")
            .color(AQUA)
            .args([holder.formatted()])
            .append(text(":")),
    )
}

pub fn list_tracks_entry(name: &str, context_set: &ContextSet, path: Text) -> Text {
    lines([
        empty()
            .append(text(">").color(DARK_AQUA))
            .append(text(" "))
            .append(
                empty()
                    .color(GREEN)
                    .append(text(name))
                    .append(text(": "))
                    .append(format_context_set_bracketed(context_set, empty())),
            ),
        empty()
            .color(GRAY)
            .append(text("  "))
            .append(text("("))
            .append(path)
            .append(text(")")),
    ])
}

pub fn list_tracks_empty(holder: &HolderName) -> Text {
    prefixed(
        tr("command.generic.show-tracks.empty")
            .color(GREEN)
            .args([empty().color(AQUA).append(holder.formatted())])
            .append(text(".")),
    )
}

pub fn permission_check_info_header(permission: &str) -> Text {
    prefixed(
        tr("command.generic.permission.check.info.title")
            .color(GREEN)
            .args([text(permission).color(AQUA)])
            .append(text(":")),
    )
}

pub fn permission_check_info_directly(
    holder: &HolderName,
    permission: &str,
    value: Tristate,
    context: &ContextSet,
) -> Text {
    prefixed(
        empty()
            .append(text("-").color(WHITE))
            .append(text(" "))
            .append(
                tr("command.generic.permission.check.info.directly")
                    .color(GRAY)
                    .args([
                        empty().color(AQUA).append(holder.formatted()),
                        text(permission).color(AQUA),
                        format_tristate(value),
                        format_context_set(context),
                    ])
                    .append(text(".")),
            ),
    )
}

pub fn permission_check_info_inherited(
    holder: &HolderName,
    permission: &str,
    value: Tristate,
    context: &ContextSet,
    inherited_from: &str,
) -> Text {
    prefixed(
        empty()
            .append(text("-").color(WHITE))
            .append(text(" "))
            .append(
                tr("command.generic.permission.check.info.inherited")
                    .color(GRAY)
                    .args([
                        empty().color(AQUA).append(holder.formatted()),
                        text(permission).color(AQUA),
                        format_tristate(value),
                        text(inherited_from).color(GREEN),
                        format_context_set(context),
                    ])
                    .append(text(".")),
            ),
    )
}

pub fn permission_check_info_not_directly(holder: &HolderName, permission: &str) -> Text {
    prefixed(
        empty()
            .append(text("-").color(WHITE))
            .append(text(" "))
            .append(
                tr("command.generic.permission.check.info.not-directly")
                    .color(GRAY)
                    .args([
                        empty().color(AQUA).append(holder.formatted()),
                        text(permission).color(AQUA),
                    ])
                    .append(text(".")),
            ),
    )
}

pub fn permission_check_info_not_inherited(holder: &HolderName, permission: &str) -> Text {
    prefixed(
        empty()
            .append(text("-").color(WHITE))
            .append(text(" "))
            .append(
                tr("command.generic.permission.check.info.not-inherited")
                    .color(GRAY)
                    .args([
                        empty().color(AQUA).append(holder.formatted()),
                        text(permission).color(AQUA),
                    ])
                    .append(text(".")),
            ),
    )
}

pub fn setpermission_success(
    permission: &str,
    value: bool,
    holder: &HolderName,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.generic.permission.set")
            .color(GREEN)
            .args([
                text(permission).color(AQUA),
                text(value).color(AQUA),
                empty().color(AQUA).append(holder.formatted()),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn already_haspermission(holder: &HolderName, permission: &str, context: &ContextSet) -> Text {
    prefixed(
        tr("command.generic.permission.already-has")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                text(permission).color(AQUA),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn setpermission_temp_success(
    permission: &str,
    value: bool,
    holder: &HolderName,
    duration: i64,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.generic.permission.set-temp")
            .color(GREEN)
            .args([
                text(permission).color(AQUA),
                text(value).color(AQUA),
                empty().color(AQUA).append(holder.formatted()),
                empty().color(AQUA).append(duration_long(duration)),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn already_has_temp_permission(
    holder: &HolderName,
    permission: &str,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.generic.permission.already-has-temp")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                text(permission).color(AQUA),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn unsetpermission_success(
    permission: &str,
    holder: &HolderName,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.generic.permission.unset")
            .color(GREEN)
            .args([
                text(permission).color(AQUA),
                empty().color(AQUA).append(holder.formatted()),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn does_not_have_permission(
    holder: &HolderName,
    permission: &str,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.generic.permission.doesnt-have")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                text(permission).color(AQUA),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn unset_temp_permission_success(
    permission: &str,
    holder: &HolderName,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.generic.permission.unset-temp")
            .color(GREEN)
            .args([
                text(permission).color(AQUA),
                empty().color(AQUA).append(holder.formatted()),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn unset_temp_permission_subtract_success(
    permission: &str,
    value: bool,
    holder: &HolderName,
    duration: i64,
    context: &ContextSet,
    duration_less: i64,
) -> Text {
    prefixed(
        tr("command.generic.permission.subtract")
            .color(GREEN)
            .args([
                text(permission).color(AQUA),
                text(value).color(AQUA),
                empty().color(AQUA).append(holder.formatted()),
                empty().color(AQUA).append(duration_long(duration)),
                format_context_set(context),
                empty().color(AQUA).append(duration_long(duration_less)),
            ])
            .append(text(".")),
    )
}

pub fn does_not_have_temp_permission(
    holder: &HolderName,
    permission: &str,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.generic.permission.doesnt-have-temp")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                text(permission).color(AQUA),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn invalid_permission_empty() -> Text {
    invalid_input_empty("permission")
}

pub fn invalid_meta_key_empty() -> Text {
    invalid_input_empty("meta-key")
}

pub fn invalid_display_name_empty() -> Text {
    invalid_input_empty("display-name")
}

pub fn shorthand_parse_error(key: &str, error: &str) -> Text {
    prefixed(
        tr("command.misc.shorthand-parse-error")
            .color(RED)
            .args([text(key).color(WHITE), text(error).color(DARK_RED)]),
    )
}

pub fn set_inherit_success(holder: &HolderName, parent: &HolderName, context: &ContextSet) -> Text {
    prefixed(
        tr("command.generic.parent.add")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                empty().color(AQUA).append(parent.formatted()),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn set_temp_inherit_success(
    holder: &HolderName,
    parent: &HolderName,
    duration: i64,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.generic.parent.add-temp")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                empty().color(AQUA).append(parent.formatted()),
                empty().color(AQUA).append(duration_long(duration)),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn set_parent_success(holder: &HolderName, parent: &HolderName, context: &ContextSet) -> Text {
    prefixed(
        tr("command.generic.parent.set")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                empty().color(AQUA).append(parent.formatted()),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn set_track_parent_success(
    holder: &HolderName,
    track: &str,
    parent: &HolderName,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.generic.parent.set-track")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                text(track).color(AQUA),
                empty().color(AQUA).append(parent.formatted()),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn unset_inherit_success(holder: &HolderName, parent: Text, context: &ContextSet) -> Text {
    prefixed(
        tr("command.generic.parent.remove")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                empty().color(AQUA).append(parent),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn unset_temp_inherit_success(holder: &HolderName, parent: Text, context: &ContextSet) -> Text {
    prefixed(
        tr("command.generic.parent.remove-temp")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                empty().color(AQUA).append(parent),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn unset_temp_inherit_subtract_success(
    holder: &HolderName,
    parent: Text,
    duration: i64,
    context: &ContextSet,
    duration_less: i64,
) -> Text {
    prefixed(
        tr("command.generic.parent.subtract")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                empty().color(AQUA).append(parent),
                empty().color(AQUA).append(duration_long(duration)),
                format_context_set(context),
                empty().color(AQUA).append(duration_long(duration_less)),
            ])
            .append(text(".")),
    )
}

pub fn illegal_date_error(invalid: &str) -> Text {
    prefixed(
        tr("command.misc.date-parse-error")
            .color(RED)
            .args([text(invalid).color(DARK_RED)])
            .append(text(".")),
    )
}

pub fn past_date_error() -> Text {
    prefixed(tr("command.misc.date-in-past-error").color(RED))
}

pub fn chat_meta_prefix_header(holder: &HolderName) -> Text {
    prefixed(
        tr("command.generic.chat-meta.info.title-prefix")
            .color(AQUA)
            .args([holder.formatted()]),
    )
}

pub fn chat_meta_suffix_header(holder: &HolderName) -> Text {
    prefixed(
        tr("command.generic.chat-meta.info.title-suffix")
            .color(AQUA)
            .args([holder.formatted()]),
    )
}

pub fn meta_header(holder: &HolderName) -> Text {
    prefixed(
        tr("command.generic.meta.info.title")
            .color(AQUA)
            .args([holder.formatted()]),
    )
}

pub fn chat_meta_prefix_none(holder: &HolderName) -> Text {
    prefixed(
        tr("command.generic.chat-meta.info.none-prefix")
            .color(AQUA)
            .args([holder.formatted()])
            .append(text(".")),
    )
}

pub fn chat_meta_suffix_none(holder: &HolderName) -> Text {
    prefixed(
        tr("command.generic.chat-meta.info.none-suffix")
            .color(AQUA)
            .args([holder.formatted()])
            .append(text(".")),
    )
}

pub fn meta_none(holder: &HolderName) -> Text {
    prefixed(
        tr("command.generic.meta.info.none")
            .color(AQUA)
            .args([holder.formatted()])
            .append(text(".")),
    )
}

pub fn meta_invalid_priority(invalid: &str) -> Text {
    prefixed(
        tr("command.misc.invalid-priority")
            .color(RED)
            .args([text(invalid).color(DARK_RED)])
            .append(text("."))
            .append(text(" "))
            .append(tr("command.misc.expected-number"))
            .append(text(".")),
    )
}

pub fn already_has_chat_meta(
    holder: &HolderName,
    kind: ChatMetaType,
    value: &str,
    priority: impl ToString,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.generic.chat-meta.already-has")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                text(kind),
                empty()
                    .color(WHITE)
                    .append(text("'"))
                    .append(format_colored_value(value))
                    .append(text("'")),
                text(priority).color(AQUA),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn already_has_temp_chat_meta(
    holder: &HolderName,
    kind: ChatMetaType,
    value: &str,
    priority: impl ToString,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.generic.chat-meta.already-has-temp")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                text(kind),
                empty()
                    .color(WHITE)
                    .append(text("'"))
                    .append(format_colored_value(value))
                    .append(text("'")),
                text(priority).color(AQUA),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn does_not_have_chat_meta(
    holder: &HolderName,
    kind: ChatMetaType,
    value: &str,
    priority: impl ToString,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.generic.chat-meta.doesnt-have")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                text(kind),
                empty()
                    .color(WHITE)
                    .append(text("'"))
                    .append(format_colored_value(value))
                    .append(text("'")),
                text(priority).color(AQUA),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn does_not_have_temp_chat_meta(
    holder: &HolderName,
    kind: ChatMetaType,
    value: &str,
    priority: impl ToString,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.generic.chat-meta.doesnt-have-temp")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                text(kind),
                empty()
                    .color(WHITE)
                    .append(text("'"))
                    .append(format_colored_value(value))
                    .append(text("'")),
                text(priority).color(AQUA),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn add_chatmeta_success(
    holder: &HolderName,
    kind: ChatMetaType,
    value: &str,
    priority: impl ToString,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.generic.chat-meta.add")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                text(kind),
                empty()
                    .color(WHITE)
                    .append(text("'"))
                    .append(format_colored_value(value))
                    .append(text("'")),
                text(priority).color(AQUA),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn add_temp_chatmeta_success(
    holder: &HolderName,
    kind: ChatMetaType,
    value: &str,
    priority: impl ToString,
    duration: i64,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.generic.chat-meta.add-temp")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                text(kind),
                empty()
                    .color(WHITE)
                    .append(text("'"))
                    .append(format_colored_value(value))
                    .append(text("'")),
                text(priority).color(AQUA),
                empty().color(AQUA).append(duration_long(duration)),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn remove_chatmeta_success(
    holder: &HolderName,
    kind: ChatMetaType,
    value: &str,
    priority: impl ToString,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.generic.chat-meta.remove")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                text(kind),
                empty()
                    .color(WHITE)
                    .append(text("'"))
                    .append(format_colored_value(value))
                    .append(text("'")),
                text(priority).color(AQUA),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn bulk_remove_chatmeta_success(
    holder: &HolderName,
    kind: ChatMetaType,
    priority: impl ToString,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.generic.chat-meta.remove-bulk")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                text(format!("{}es", kind)),
                text(priority).color(AQUA),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn remove_temp_chatmeta_success(
    holder: &HolderName,
    kind: ChatMetaType,
    value: &str,
    priority: impl ToString,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.generic.chat-meta.remove-temp")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                text(kind),
                empty()
                    .color(WHITE)
                    .append(text("'"))
                    .append(text(value))
                    .append(text("'")),
                text(priority).color(AQUA),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn bulk_remove_temp_chatmeta_success(
    holder: &HolderName,
    kind: ChatMetaType,
    priority: impl ToString,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.generic.chat-meta.remove-temp-bulk")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                text(format!("{}es", kind)),
                text(priority).color(AQUA),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn already_has_meta(holder: &HolderName, key: &str, value: &str, context: &ContextSet) -> Text {
    prefixed(
        tr("command.generic.meta.already-has")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                empty()
                    .color(WHITE)
                    .append(text("'"))
                    .append(text(key))
                    .append(text("'")),
                empty()
                    .color(WHITE)
                    .append(text("'"))
                    .append(format_colored_value(value))
                    .append(text("'")),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn already_has_temp_meta(
    holder: &HolderName,
    key: &str,
    value: &str,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.generic.meta.already-has-temp")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                empty()
                    .color(WHITE)
                    .append(text("'"))
                    .append(text(key))
                    .append(text("'")),
                empty()
                    .color(WHITE)
                    .append(text("'"))
                    .append(format_colored_value(value))
                    .append(text("'")),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn doesnt_have_meta(holder: &HolderName, key: &str, context: &ContextSet) -> Text {
    prefixed(
        tr("command.generic.meta.doesnt-have")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                empty()
                    .color(WHITE)
                    .append(text("'"))
                    .append(text(key))
                    .append(text("'")),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn doesnt_have_temp_meta(holder: &HolderName, key: &str, context: &ContextSet) -> Text {
    prefixed(
        tr("command.generic.meta.doesnt-have-temp")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(holder.formatted()),
                empty()
                    .color(WHITE)
                    .append(text("'"))
                    .append(text(key))
                    .append(text("'")),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn set_meta_success(key: &str, value: &str, holder: &HolderName, context: &ContextSet) -> Text {
    prefixed(
        tr("command.generic.meta.set")
            .color(GREEN)
            .args([
                empty()
                    .color(WHITE)
                    .append(text("'"))
                    .append(text(key))
                    .append(text("'")),
                empty()
                    .color(WHITE)
                    .append(text("'"))
                    .append(format_colored_value(value))
                    .append(text("'")),
                empty().color(AQUA).append(holder.formatted()),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn set_meta_temp_success(
    key: &str,
    value: &str,
    holder: &HolderName,
    duration: i64,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.generic.meta.set-temp")
            .color(GREEN)
            .args([
                empty()
                    .color(WHITE)
                    .append(text("'"))
                    .append(text(key))
                    .append(text("'")),
                empty()
                    .color(WHITE)
                    .append(text("'"))
                    .append(format_colored_value(value))
                    .append(text("'")),
                empty().color(AQUA).append(holder.formatted()),
                empty().color(AQUA).append(duration_long(duration)),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn unset_meta_success(key: &str, holder: &HolderName, context: &ContextSet) -> Text {
    prefixed(
        tr("command.generic.meta.unset")
            .color(GREEN)
            .args([
                empty()
                    .color(WHITE)
                    .append(text("'"))
                    .append(text(key))
                    .append(text("'")),
                empty().color(AQUA).append(holder.formatted()),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn unset_meta_temp_success(key: &str, holder: &HolderName, context: &ContextSet) -> Text {
    prefixed(
        tr("command.generic.meta.unset-temp")
            .color(GREEN)
            .args([
                empty()
                    .color(WHITE)
                    .append(text("'"))
                    .append(text(key))
                    .append(text("'")),
                empty().color(AQUA).append(holder.formatted()),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn bulk_update_disabled() -> Text {
    prefixed(
        tr("command.bulkupdate.disabled")
            .color(RED)
            .append(text(".")),
    )
}

pub fn bulk_update_must_use_console() -> Text {
    prefixed(
        tr("command.bulkupdate.must-use-console")
            .color(RED)
            .append(text(".")),
    )
}

pub fn bulk_update_invalid_data_type() -> Text {
    prefixed(
        tr("command.bulkupdate.invalid-data-type")
            .color(RED)
            .args([text("'all', 'users' or 'groups'")])
            .append(text(".")),
    )
}

pub fn bulk_update_invalid_constraint(invalid: &str) -> Text {
    prefixed(
        tr("command.bulkupdate.invalid-constraint")
            .color(RED)
            .args([text(invalid).color(DARK_RED)])
            .append(text("."))
            .append(text(" "))
            .append(
                tr("command.bulkupdate.invalid-constraint-format")
                    .args([empty()
                        .append(text("'"))
                        .append(text("<field> <comparison operator> <value>").color(WHITE))
                        .append(text("'"))])
                    .append(text(".")),
            ),
    )
}

pub fn bulk_update_invalid_comparison(invalid: &str) -> Text {
    prefixed(
        tr("command.bulkupdate.invalid-comparison")
            .color(RED)
            .args([empty()
                .append(text("'"))
                .append(text(invalid).color(DARK_RED))
                .append(text("'"))])
            .append(text("."))
            .append(text(" "))
            .append(
                tr("command.bulkupdate.invalid-comparison-format")
                    .color(WHITE)
                    .args([text("==  !=  ~~  ~!")]),
            ),
    )
}

pub fn bulk_update_queued(id: &str) -> Text {
    prefixed(
        tr("command.bulkupdate.queued")
            .color(GREEN)
            .append(text("."))
            .append(text(" "))
            .append(
                empty()
                    .color(GRAY)
                    .append(text("("))
                    .append(text(id).color(WHITE))
                    .append(text(")")),
            ),
    )
}

pub fn bulk_update_confirm(label: &str, id: &str) -> Text {
    prefixed(
        tr("command.bulkupdate.confirm")
            .color(GREEN)
            .args([text(format!("/{} bulkupdate confirm {}", label, id)).color(AQUA)])
            .append(text(".")),
    )
}

pub fn bulk_update_unknown_id(id: &str) -> Text {
    prefixed(
        tr("command.bulkupdate.unknown-id")
            .color(GREEN)
            .args([text(id).color(AQUA)])
            .append(text(".")),
    )
}

pub fn bulk_update_starting() -> Text {
    prefixed(
        tr("command.bulkupdate.starting")
            .color(GREEN)
            .append(text(".")),
    )
}

pub fn bulk_update_success() -> Text {
    prefixed(
        tr("command.bulkupdate.success")
            .color(AQUA)
            .append(text(".")),
    )
}

pub fn bulk_update_statistics(
    nodes: impl ToString,
    users: impl ToString,
    groups: impl ToString,
) -> Text {
    lines([
        prefixed(
            tr("command.bulkupdate.success.statistics.nodes")
                .color(AQUA)
                .append(text(": "))
                .append(text(nodes).color(GREEN)),
        ),
        prefixed(
            tr("command.bulkupdate.success.statistics.users")
                .color(AQUA)
                .append(text(": "))
                .append(text(users).color(GREEN)),
        ),
        prefixed(
            tr("command.bulkupdate.success.statistics.groups")
                .color(AQUA)
                .append(text(": "))
                .append(text(groups).color(GREEN)),
        ),
    ])
}

pub fn bulk_update_failure() -> Text {
    prefixed(
        tr("command.bulkupdate.failure")
            .color(RED)
            .append(text(".")),
    )
}

pub fn translations_searching() -> Text {
    prefixed(tr("command.translations.searching").color(GRAY))
}

pub fn translations_searching_error() -> Text {
    prefixed(
        empty()
            .color(RED)
            .append(tr("command.translations.searching-error"))
            .append(text("."))
            .append(text(" "))
            .append(tr("command.misc.check-console-for-errors"))
            .append(text(".")),
    )
}

pub fn installed_translations(locales: &[String]) -> Text {
    prefixed(
        tr("command.translations.installed-translations")
            .color(GREEN)
            .append(text(":"))
            .append(text(" "))
            .append(format_string_list(locales)),
    )
}

pub fn available_translations_header() -> Text {
    prefixed(
        tr("command.translations.available-translations")
            .color(GREEN)
            .append(text(":")),
    )
}

pub fn available_translations_entry(
    tag: &str,
    name: &str,
    percent: impl ToString,
    contributors: &[String],
) -> Text {
    prefixed(
        empty()
            .color(GRAY)
            .append(text("- "))
            .append(text(tag).color(AQUA))
            .append(text(" ("))
            .append(text(name).color(WHITE))
            .append(text(") - "))
            .append(
                tr("command.translations.percent-translated").args([text(percent).color(GREEN)]),
            )
            .append_if(!contributors.is_empty(), || {
                text(" - ")
                    .append(tr("command.translations.translations-by"))
                    .append(text(" "))
                    .append(format_string_list(contributors))
            }),
    )
}

pub fn translations_download_prompt(label: &str) -> Text {
    lines([
        prefixed(
            tr("command.translations.download-prompt")
                .color(AQUA)
                .args([text(format!("/{} translations install", label)).color(GREEN)])
                .append(text(".")),
        ),
        prefixed(
            tr("command.translations.download-override-warning")
                .color(GRAY)
                .append(text(".")),
        ),
    ])
}

pub fn translations_installing() -> Text {
    prefixed(tr("command.translations.installing").color(AQUA))
}

pub fn translations_installing_specific(name: &str) -> Text {
    prefixed(
        tr("command.translations.installing-specific")
            .color(GREEN)
            .args([text(name)]),
    )
}

pub fn translations_install_complete() -> Text {
    prefixed(
        tr("command.translations.install-complete")
            .color(AQUA)
            .append(text(".")),
    )
}

pub fn translations_download_error(name: &str) -> Text {
    prefixed(
        empty()
            .color(RED)
            .append(tr("command.translations.download-error").args([text(name).color(DARK_RED)]))
            .append(text("."))
            .append(text(" "))
            .append(tr("command.misc.check-console-for-errors"))
            .append(text(".")),
    )
}

pub fn info_parent_header() -> Text {
    prefixed(
        empty()
            .color(GREEN)
            .append(text("- ").color(WHITE))
            .append(tr("command.generic.info.parent.title"))
            .append(text(":")),
    )
}

pub fn info_temp_parent_header() -> Text {
    prefixed(
        empty()
            .color(GREEN)
            .append(text("- ").color(WHITE))
            .append(tr("command.generic.info.parent.temporary-title"))
            .append(text(":")),
    )
}

pub fn info_parent_node_entry(node: &Node) -> Text {
    prefixed(
        empty()
            .append(text("    >").color(DARK_AQUA))
            .append(text(" "))
            .append(text(node.group_name().unwrap_or_default()).color(WHITE))
            .append(text(" "))
            .append(format_context_set_bracketed(&node.contexts, empty())),
    )
}

pub fn info_parent_temporary_node_entry(node: &Node) -> Text {
    lines([
        prefixed(
            empty()
                .append(text("    > ").color(DARK_AQUA))
                .append(text(node.group_name().unwrap_or_default()).color(WHITE))
                .append(text(" "))
                .append(format_context_set_bracketed(&node.contexts, empty())),
        ),
        prefixed(
            empty()
                .color(DARK_GREEN)
                .append(text("    -    "))
                .append(tr("command.generic.info.expires-in"))
                .append(text(" "))
                .append(duration_long(left(node))),
        ),
    ])
}

pub fn user_removegroup_error_primary() -> Text {
    prefixed(
        tr("command.user.removegroup.error-primary")
            .color(GREEN)
            .append(text(".")),
    )
}

pub fn user_primarygroup_success(user: &HolderName, group: &HolderName) -> Text {
    prefixed(
        tr("command.user.primarygroup.set")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(user.formatted()),
                empty().color(AQUA).append(group.formatted()),
            ])
            .append(text(".")),
    )
}

pub fn user_primarygroup_warn_option(option: &str) -> Text {
    prefixed(
        tr("command.user.primarygroup.warn-option")
            .color(GREEN)
            .args([text(option)])
            .append(text(".")),
    )
}

pub fn user_primarygroup_error_alreadyhas(user: &HolderName, group: &HolderName) -> Text {
    prefixed(
        tr("command.user.primarygroup.already-has")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(user.formatted()),
                empty().color(AQUA).append(group.formatted()),
            ])
            .append(text(".")),
    )
}

pub fn user_primarygroup_error_notmember(user: &HolderName, group: &HolderName) -> Text {
    prefixed(
        tr("command.user.primarygroup.not-member")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(user.formatted()),
                empty().color(AQUA).append(group.formatted()),
            ])
            .append(text(".")),
    )
}

pub fn user_track_error_not_contain_group(user: &HolderName, track: &str) -> Text {
    prefixed(
        tr("command.user.track.error-not-contain-group")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(user.formatted()),
                text(track).color(AQUA),
            ])
            .append(text(".")),
    )
}

pub fn user_track_error_ambiguous_track_selection() -> Text {
    prefixed(
        tr("command.user.track.unsure-which-track")
            .color(RED)
            .append(text(".")),
    )
}

pub fn user_track_added_to_first(
    user: &HolderName,
    track: &str,
    group: &str,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.user.promote.added-to-first")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(user.formatted()),
                text(track).color(AQUA),
                text(group).color(AQUA),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn user_promote_not_on_track(user: &HolderName, track: &str) -> Text {
    prefixed(
        tr("command.user.promote.not-on-track")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(user.formatted()),
                text(track).color(AQUA),
            ])
            .append(text(".")),
    )
}

pub fn user_promote_success(
    user: &HolderName,
    track: &str,
    from: &str,
    to: &str,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.user.promote.success")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(user.formatted()),
                text(track).color(AQUA),
                text(from).color(AQUA),
                text(to).color(AQUA),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn user_promote_error_endoftrack(track: &str, user: &HolderName) -> Text {
    prefixed(
        tr("command.user.promote.end-of-track")
            .color(GREEN)
            .args([
                text(track).color(AQUA),
                empty().color(AQUA).append(user.formatted()),
            ])
            .append(text(".")),
    )
}

pub fn user_promote_error_malformed(name: &str) -> Text {
    lines([
        prefixed(
            tr("command.user.promote.next-group-deleted")
                .color(GREEN)
                .args([text(name).color(AQUA)])
                .append(text("."))
                .append(text(" "))
                .append(tr("command.user.promote.unable-to-promote"))
                .append(text(".")),
        ),
        prefixed(
            tr("command.user.track.missing-group-advice")
                .color(GREEN)
                .append(text(".")),
        ),
    ])
}

pub fn user_demote_success(
    user: &HolderName,
    track: &str,
    from: &str,
    to: &str,
    context: &ContextSet,
) -> Text {
    prefixed(
        tr("command.user.demote.success")
            .color(GREEN)
            .args([
                empty().color(AQUA).append(user.formatted()),
                text(track).color(AQUA),
                text(from).color(AQUA),
                text(to).color(AQUA),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn user_demote_endoftrack(track: &str, user: &HolderName, group: &str) -> Text {
    prefixed(
        tr("command.user.demote.end-of-track")
            .color(GREEN)
            .args([
                text(track).color(AQUA),
                empty().color(AQUA).append(user.formatted()),
                text(group).color(AQUA),
            ])
            .append(text(".")),
    )
}

pub fn user_demote_endoftrack_not_removed(track: &str, user: &HolderName) -> Text {
    prefixed(
        tr("command.user.demote.end-of-track-not-removed")
            .color(GREEN)
            .args([
                text(track).color(AQUA),
                empty().color(AQUA).append(user.formatted()),
            ])
            .append(text(".")),
    )
}

pub fn user_demote_error_malformed(name: &str) -> Text {
    lines([
        prefixed(
            tr("command.user.demote.previous-group-deleted")
                .color(GREEN)
                .args([text(name).color(AQUA)])
                .append(text("."))
                .append(text(" "))
                .append(tr("command.user.demote.unable-to-demote"))
                .append(text(".")),
        ),
        prefixed(
            tr("command.user.track.missing-group-advice")
                .color(GREEN)
                .append(text(".")),
        ),
    ])
}

pub fn group_set_weight(weight: impl ToString, group: &HolderName) -> Text {
    prefixed(
        tr("command.group.setweight.set")
            .color(GREEN)
            .args([
                text(weight).color(AQUA),
                empty().color(AQUA).append(group.formatted()),
            ])
            .append(text(".")),
    )
}

pub fn group_set_display_name_doesnt_have(group: &str) -> Text {
    prefixed(
        tr("command.group.setdisplayname.doesnt-have")
            .color(GREEN)
            .args([text(group).color(AQUA)])
            .append(text(".")),
    )
}

pub fn group_set_display_name_already_has(group: &str, display_name: &str) -> Text {
    prefixed(
        tr("command.group.setdisplayname.already-has")
            .color(GREEN)
            .args([text(group).color(AQUA), text(display_name).color(AQUA)])
            .append(text(".")),
    )
}

pub fn group_set_display_name_already_in_use(display_name: &str, group: &str) -> Text {
    prefixed(
        tr("command.group.setdisplayname.already-in-use")
            .color(GREEN)
            .args([text(display_name).color(AQUA), text(group).color(AQUA)])
            .append(text(".")),
    )
}

pub fn group_set_display_name(display_name: &str, group: &str, context: &ContextSet) -> Text {
    prefixed(
        tr("command.group.setdisplayname.set")
            .color(GREEN)
            .args([
                text(display_name).color(AQUA),
                text(group).color(AQUA),
                format_context_set(context),
            ])
            .append(text(".")),
    )
}

pub fn group_set_display_name_removed(group: &str, context: &ContextSet) -> Text {
    prefixed(
        tr("command.group.setdisplayname.removed")
            .color(GREEN)
            .args([text(group).color(AQUA), format_context_set(context)])
            .append(text(".")),
    )
}

pub fn track_info(name: &str, path: Text) -> Text {
    lines([
        prefixed(
            empty()
                .color(AQUA)
                .append(text(">").bold())
                .append(text(" "))
                .append(tr("command.track.info.showing-track"))
                .append(text(": "))
                .append(text(name).color(WHITE)),
        ),
        prefixed(
            empty()
                .color(GRAY)
                .append(text("-").color(WHITE))
                .append(text(" "))
                .append(tr("command.track.info.path-property"))
                .append(text(": "))
                .append(path),
        ),
    ])
}

pub fn track_path(groups: &[String]) -> Text {
    prefixed(format_track_path(groups))
}

pub fn track_path_highlighted(groups: &[String], highlighted: &str) -> Text {
    prefixed(format_track_path_at(groups, highlighted))
}

pub fn track_path_highlighted_progression(
    groups: &[String],
    highlighted_first: &str,
    highlighted_second: &str,
    reversed: bool,
) -> Text {
    prefixed(format_track_move(
        groups,
        highlighted_first,
        highlighted_second,
        reversed,
    ))
}

pub fn track_clear(name: &str) -> Text {
    prefixed(
        tr("command.track.clear")
            .color(GREEN)
            .args([text(name).color(AQUA)])
            .append(text(".")),
    )
}

pub fn track_append_success(group: &str, track: &str) -> Text {
    prefixed(
        tr("command.track.append.success")
            .color(GREEN)
            .args([text(group).color(AQUA), text(track).color(AQUA)])
            .append(text(".")),
    )
}

pub fn track_insert_success(group: &str, track: &str, position: impl ToString) -> Text {
    prefixed(
        tr("command.track.insert.success")
            .color(GREEN)
            .args([
                text(group).color(AQUA),
                text(track).color(AQUA),
                text(position).color(AQUA),
            ])
            .append(text(".")),
    )
}

pub fn track_insert_error_number(invalid: &str) -> Text {
    prefixed(
        tr("command.track.insert.error-number")
            .color(RED)
            .args([text(invalid)])
            .append(text(".")),
    )
}

pub fn track_insert_error_invalid_pos(position: impl ToString) -> Text {
    prefixed(
        tr("command.track.insert.error-invalid-pos")
            .color(RED)
            .args([text(position).color(DARK_RED)])
            .append(text("."))
            .append(text(" "))
            .append(
                empty()
                    .color(GRAY)
                    .append(text("("))
                    .append(tr("command.track.insert.error-invalid-pos-reason"))
                    .append(text(")")),
            ),
    )
}

pub fn track_remove_success(group: &str, track: &str) -> Text {
    prefixed(
        tr("command.track.remove.success")
            .color(GREEN)
            .args([text(group).color(AQUA), text(track).color(AQUA)])
            .append(text(".")),
    )
}

pub fn log_load_error() -> Text {
    prefixed(tr("command.log.load-error").color(RED).append(text(".")))
}

pub fn log_invalid_page_range(max_page: impl ToString) -> Text {
    prefixed(
        empty()
            .color(RED)
            .append(tr("command.log.invalid-page"))
            .append(text("."))
            .append(text(" "))
            .append(
                tr("command.log.invalid-page-range")
                    .args([text(1).color(DARK_RED), text(max_page).color(DARK_RED)]),
            )
            .append(text(".")),
    )
}

pub fn log_no_entries() -> Text {
    prefixed(tr("command.log.empty").color(AQUA).append(text(".")))
}

pub fn log_notify_console() -> Text {
    prefixed(
        tr("command.log.notify.error-console")
            .color(RED)
            .append(text(".")),
    )
}

pub fn log_notify_toggle_on() -> Text {
    prefixed(
        tr("command.log.notify.changed-state")
            .color(AQUA)
            .args([tr("command.log.notify.enabled-term").color(GREEN)])
            .append(text(".")),
    )
}

pub fn log_notify_toggle_off() -> Text {
    prefixed(
        tr("command.log.notify.changed-state")
            .color(AQUA)
            .args([tr("command.log.notify.disabled-term").color(RED)])
            .append(text(".")),
    )
}

pub fn log_notify_already_on() -> Text {
    prefixed(
        tr("command.log.notify.already-on")
            .color(RED)
            .append(text(".")),
    )
}

pub fn log_notify_already_off() -> Text {
    prefixed(
        tr("command.log.notify.already-off")
            .color(RED)
            .append(text(".")),
    )
}

pub fn log_notify_unknown() -> Text {
    prefixed(
        tr("command.log.notify.invalid-state")
            .color(RED)
            .args([text("\"on\""), text("\"off\"")])
            .append(text(".")),
    )
}

pub fn log_search_header(query: &str, page: impl ToString, total_pages: impl ToString) -> Text {
    prefixed(
        empty()
            .color(GREEN)
            .append(tr("command.log.show.search").args([text(query).color(AQUA)]))
            .append(text("  "))
            .append(
                empty()
                    .color(GRAY)
                    .append(text("("))
                    .append(
                        tr("command.misc.page")
                            .args([text(page).color(WHITE), text(total_pages).color(WHITE)]),
                    )
                    .append(text(")")),
            ),
    )
}

pub fn log_recent_header(page: impl ToString, total_pages: impl ToString) -> Text {
    prefixed(
        empty()
            .color(GREEN)
            .append(tr("command.log.show.recent"))
            .append(text("  "))
            .append(
                empty()
                    .color(GRAY)
                    .append(text("("))
                    .append(
                        tr("command.misc.page")
                            .args([text(page).color(WHITE), text(total_pages).color(WHITE)]),
                    )
                    .append(text(")")),
            ),
    )
}

pub fn log_recent_by_header(name: &str, page: impl ToString, total_pages: impl ToString) -> Text {
    prefixed(
        empty()
            .color(GREEN)
            .append(tr("command.log.show.by").args([text(name).color(AQUA)]))
            .append(text("  "))
            .append(
                empty()
                    .color(GRAY)
                    .append(text("("))
                    .append(
                        tr("command.misc.page")
                            .args([text(page).color(WHITE), text(total_pages).color(WHITE)]),
                    )
                    .append(text(")")),
            ),
    )
}

pub fn log_history_user_header(
    name: &str,
    page: impl ToString,
    total_pages: impl ToString,
) -> Text {
    prefixed(
        empty()
            .color(GREEN)
            .append(tr("command.log.show.history").args([text("user"), text(name).color(AQUA)]))
            .append(text("  "))
            .append(
                empty()
                    .color(GRAY)
                    .append(text("("))
                    .append(
                        tr("command.misc.page")
                            .args([text(page).color(WHITE), text(total_pages).color(WHITE)]),
                    )
                    .append(text(")")),
            ),
    )
}

pub fn log_history_group_header(
    name: &str,
    page: impl ToString,
    total_pages: impl ToString,
) -> Text {
    prefixed(
        empty()
            .color(GREEN)
            .append(tr("command.log.show.history").args([text("group"), text(name).color(AQUA)]))
            .append(text("  "))
            .append(
                empty()
                    .color(GRAY)
                    .append(text("("))
                    .append(
                        tr("command.misc.page")
                            .args([text(page).color(WHITE), text(total_pages).color(WHITE)]),
                    )
                    .append(text(")")),
            ),
    )
}

pub fn log_history_track_header(
    name: &str,
    page: impl ToString,
    total_pages: impl ToString,
) -> Text {
    prefixed(
        empty()
            .color(GREEN)
            .append(tr("command.log.show.history").args([text("track"), text(name).color(AQUA)]))
            .append(text("  "))
            .append(
                empty()
                    .color(GRAY)
                    .append(text("("))
                    .append(
                        tr("command.misc.page")
                            .args([text(page).color(WHITE), text(total_pages).color(WHITE)]),
                    )
                    .append(text(")")),
            ),
    )
}

pub fn import_already_running() -> Text {
    prefixed(
        empty()
            .color(RED)
            .append(tr("command.import.already-running"))
            .append(text("."))
            .append(text(" "))
            .append(tr("command.misc.wait-to-finish"))
            .append(text(".")),
    )
}

pub fn export_already_running() -> Text {
    prefixed(
        empty()
            .color(RED)
            .append(tr("command.export.already-running"))
            .append(text("."))
            .append(text(" "))
            .append(tr("command.misc.wait-to-finish"))
            .append(text(".")),
    )
}

pub fn file_not_within_directory(file: &str) -> Text {
    prefixed(
        empty()
            .color(RED)
            .append(tr("command.import.error-term"))
            .append(text(": "))
            .append(tr("command.misc.file-must-be-in-data").args([text(file).color(DARK_RED)]))
            .append(text(".")),
    )
}

pub fn export_file_already_exists(file: &str) -> Text {
    prefixed(
        empty()
            .color(RED)
            .append(tr("command.export.error-term"))
            .append(text(": "))
            .append(tr("command.export.file.already-exists").args([text(file).color(DARK_RED)]))
            .append(text(".")),
    )
}

pub fn export_file_not_writable(file: &str) -> Text {
    prefixed(
        empty()
            .color(RED)
            .append(tr("command.export.error-term"))
            .append(text(": "))
            .append(tr("command.export.file.not-writable").args([text(file).color(DARK_RED)]))
            .append(text(".")),
    )
}

pub fn export_file_failure() -> Text {
    prefixed(
        tr("command.export.file-unexpected-error-writing")
            .color(RED)
            .append(text(".")),
    )
}

pub fn export_file_success(file: &str) -> Text {
    prefixed(
        tr("command.export.file.success")
            .color(GREEN)
            .args([text(file).color(AQUA)])
            .append(text(".")),
    )
}

pub fn export_web_success(paste_id: &str, label: &str) -> Text {
    lines([
        prefixed(
            empty()
                .color(GREEN)
                .append(tr("command.export.web.export-code"))
                .append(text(": "))
                .append(text(paste_id).color(GRAY)),
        ),
        tr("command.export.web.import-command-description")
            .color(GRAY)
            .append(text(":")),
        text(format!("/{} import {} --upload", label, paste_id)).color(GREEN),
    ])
}

pub fn import_file_doesnt_exist(file: &str) -> Text {
    prefixed(
        empty()
            .color(RED)
            .append(tr("command.import.error-term"))
            .append(text(": "))
            .append(tr("command.import.file.doesnt-exist").args([text(file).color(DARK_RED)]))
            .append(text(".")),
    )
}

pub fn import_file_not_readable(file: &str) -> Text {
    prefixed(
        empty()
            .color(RED)
            .append(tr("command.import.error-term"))
            .append(text(": "))
            .append(tr("command.import.file.not-readable").args([text(file).color(DARK_RED)]))
            .append(text(".")),
    )
}

pub fn import_file_read_failure() -> Text {
    prefixed(
        empty()
            .color(RED)
            .append(tr("command.import.file.unexpected-error-reading"))
            .append(text("."))
            .append(text(" "))
            .append(
                empty()
                    .append(text("("))
                    .append(tr("command.import.file.correct-format"))
                    .append(text(")")),
            ),
    )
}

pub fn import_web_invalid_code(code: &str) -> Text {
    prefixed(
        empty()
            .color(RED)
            .append(tr("command.misc.invalid-code"))
            .append(text("."))
            .append(text(" "))
            .append(
                empty()
                    .color(GRAY)
                    .append(text("("))
                    .append(text(code))
                    .append(text(")")),
            ),
    )
}

pub fn http_request_failure(code: impl ToString, message: &str) -> Text {
    prefixed(
        empty()
            .color(RED)
            .append(tr("command.misc.bytebin-unable-to-communicate"))
            .append(text("."))
            .append(text(" "))
            .append(
                empty()
                    .append(text("("))
                    .append(tr("command.misc.response-code-key"))
                    .append(text(" "))
                    .append(text(code))
                    .append(text(", "))
                    .append(tr("command.misc.error-message-key"))
                    .append(text("='"))
                    .append(text(message))
                    .append(text("'"))
                    .append(text(")")),
            ),
    )
}

pub fn http_unknown_failure() -> Text {
    prefixed(
        empty()
            .color(RED)
            .append(tr("command.misc.bytebin-unable-to-communicate"))
            .append(text("."))
            .append(text(" "))
            .append(tr("command.misc.check-console-for-errors"))
            .append(text(".")),
    )
}

pub fn import_unable_to_read(code: &str) -> Text {
    prefixed(
        empty()
            .color(RED)
            .append(tr("command.import.web.unable-to-read"))
            .append(text("."))
            .append(text(" "))
            .append(
                empty()
                    .color(GRAY)
                    .append(text("("))
                    .append(text(code))
                    .append(text(")")),
            ),
    )
}

pub fn import_progress(
    percent: impl ToString,
    processed: impl ToString,
    total: impl ToString,
) -> Text {
    prefixed(
        empty()
            .append(
                empty()
                    .color(AQUA)
                    .append(text("("))
                    .append(tr("command.import.term"))
                    .append(text(")")),
            )
            .append(text(" -> ").color(AQUA))
            .append(
                tr("command.import.progress.percent")
                    .color(WHITE)
                    .args([text(percent)]),
            )
            .append(text(" - ").color(GRAY))
            .append(
                tr("command.import.progress.operations")
                    .color(WHITE)
                    .args([text(processed).color(AQUA), text(total).color(AQUA)])
                    .append(text(".")),
            ),
    )
}

pub fn import_start() -> Text {
    prefixed(
        empty()
            .color(WHITE)
            .append(
                empty()
                    .color(AQUA)
                    .append(text("("))
                    .append(tr("command.import.term"))
                    .append(text(")")),
            )
            .append(text(" -> ").color(AQUA))
            .append(tr("command.import.starting"))
            .append(text(".")),
    )
}

pub fn import_info(msg: &str) -> Text {
    prefixed(
        empty()
            .color(WHITE)
            .append(
                empty()
                    .color(AQUA)
                    .append(text("("))
                    .append(tr("command.import.term"))
                    .append(text(")")),
            )
            .append(text(" -> ").color(AQUA))
            .append(text(msg))
            .append(text(".")),
    )
}

pub fn import_end_complete(seconds: f64) -> Text {
    prefixed(
        empty()
            .color(GRAY)
            .append(
                empty()
                    .color(AQUA)
                    .append(text("("))
                    .append(tr("command.import.term"))
                    .append(text(")")),
            )
            .append(text(" "))
            .append(tr("command.import.completed").color(GREEN).bold())
            .append(text(" - "))
            .append(tr("command.import.duration").args([text(seconds).color(AQUA)]))
            .append(text(".")),
    )
}

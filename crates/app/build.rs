fn main() {
    // Without an app manifest every window may call every registered command.
    // Listing them here makes them permission-gated (see capabilities/default.json).
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(&[
                "view",
                "ui_ready",
                "startup_view",
                "set_startup",
                "dismiss_startup_notice",
                "dismiss_first_start_notice",
                "dismiss_past_games",
                "shell_view",
                "set_main_team",
                "send_feedback",
                "take_feedback_request",
                "dismiss_trouble",
                "set_language",
                "install_update",
                "dismiss_update",
                "check_for_updates",
                "about_info",
                "take_about_request",
                "link_info",
                "link_pc",
                "cancel_link",
                "unlink_pc",
                "startgg_info",
                "connect_startgg",
                "leave_startgg",
                "mark_startgg",
                "merge_sets",
            ])),
    )
    .unwrap();
}

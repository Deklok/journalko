fn main() {
    // Without an app manifest every window may call every registered command.
    // Listing them here makes them permission-gated (see capabilities/default.json).
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(&[
                "history_page",
                "set_detail",
                "ui_ready",
                "startup_view",
                "set_startup",
                "dismiss_startup_notice",
                "dismiss_first_start_notice",
                "shell_view",
                "home_view",
                "team_list",
                "set_main_team",
                "characters_view",
                "character_detail",
                "training_view",
                "lab_sessions_page",
                "rivals_view",
                "rival_detail",
                "send_feedback",
                "take_feedback_request",
                "dismiss_trouble",
                "set_language",
                "install_update",
                "dismiss_update",
                "check_for_updates",
                "about_info",
                "take_about_request",
            ])),
    )
    .unwrap();
}

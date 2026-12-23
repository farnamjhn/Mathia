/// Every command the frontend may call. Listing them in the app manifest puts
/// them under Tauri's ACL: a window can invoke one only if a capability
/// (`capabilities/default.json`) grants its `allow-…` permission.
const COMMANDS: &[&str] = &[
    "pick_markdown",
    "pick_documents",
    "convert_documents",
    "save_text_markdown",
    "grant_paths",
    "startup_file",
    "analyze",
    "compile",
    "apply_live_edit",
    "write_source_files",
    "export",
    "export_markdown",
    "export_pdf",
    "fix_markdown",
    "get_config",
    "set_config",
    "reset_config",
    "load_config",
    "save_config",
    "get_color_scheme",
    "set_color_scheme",
    "reset_color_scheme",
    "export_color_scheme",
    "import_color_scheme",
    "open_colors_window",
    "set_window_theme",
    "source_stamp",
    "set_overrides",
    "save_overrides",
    "load_overrides",
    "export_folder",
    "recent_files",
    "open_recent",
    "clear_recent",
    "set_document_state",
    "get_decision_model",
    "set_decision_model",
    "test_decision_model",
    "run_decision_model",
    "app_version",
    "check_for_update",
    "install_update",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run the Tauri build script");
}

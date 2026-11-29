//! Persistence for the user's document color scheme.

use std::path::PathBuf;

use math_core::ColorScheme;
use tauri::{AppHandle, Manager};

const FILE_NAME: &str = "colors.json";

fn path(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_data_dir()
        .ok()
        .map(|dir| dir.join(FILE_NAME))
}

/// Loads the saved scheme, ignoring a missing or corrupt file.
pub fn load(app: &AppHandle) -> Option<ColorScheme> {
    let path = path(app)?;
    match ColorScheme::load(&path) {
        Ok(scheme) => Some(scheme),
        Err(message) => {
            eprintln!(
                "mathia: ignoring color scheme {}: {message}; using the built-in palette",
                path.display()
            );
            None
        }
    }
}

pub fn save(app: &AppHandle, scheme: &ColorScheme) -> Result<(), String> {
    let path = path(app).ok_or_else(|| "no application data directory".to_string())?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    scheme.save(&path)
}

/// Removes the saved scheme so the built-in defaults apply on the next launch.
pub fn clear(app: &AppHandle) {
    if let Some(path) = path(app) {
        let _ = std::fs::remove_file(path);
    }
}

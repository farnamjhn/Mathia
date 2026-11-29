//! User-editable colors for the compiled HTML document.
//!
//! A [`ColorScheme`] holds one [`Palette`] per light/dark mode. Only the roles
//! listed in [`COLOR_FIELDS`] are exposed; the rest of the document's gray
//! variables keep their built-in values.

use std::fmt::Write as _;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Current version of the exported color-scheme file.
pub const COLOR_SCHEME_VERSION: u32 = 1;

/// One editable color role and the CSS variable it overrides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ColorField {
    pub key: &'static str,
    pub label: &'static str,
    pub css_var: &'static str,
}

/// The roles shown in the Color Palette window, in display order.
pub const COLOR_FIELDS: [ColorField; 10] = [
    ColorField {
        key: "text",
        label: "Main text",
        css_var: "--mx-text",
    },
    ColorField {
        key: "background",
        label: "Page background",
        css_var: "--mx-bg",
    },
    ColorField {
        key: "background_secondary",
        label: "Secondary background",
        css_var: "--mx-bg-secondary",
    },
    ColorField {
        key: "surface",
        label: "Card surface",
        css_var: "--mx-surface",
    },
    ColorField {
        key: "muted_text",
        label: "Muted text",
        css_var: "--mx-gray-600",
    },
    ColorField {
        key: "border",
        label: "Border",
        css_var: "--mx-border",
    },
    ColorField {
        key: "code_background",
        label: "Code background",
        css_var: "--mx-code-bg",
    },
    ColorField {
        key: "code_text",
        label: "Code text",
        css_var: "--mx-code-fg",
    },
    ColorField {
        key: "highlight_background",
        label: "Highlight background",
        css_var: "--mx-highlight-bg",
    },
    ColorField {
        key: "highlight_text",
        label: "Highlight text",
        css_var: "--mx-highlight-fg",
    },
];

/// One mode's colors. Values are normalized `#rrggbb` or `#rrggbbaa` strings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Palette {
    pub text: String,
    pub background: String,
    pub background_secondary: String,
    pub surface: String,
    pub muted_text: String,
    pub border: String,
    pub code_background: String,
    pub code_text: String,
    pub highlight_background: String,
    pub highlight_text: String,
}

impl Palette {
    fn light_default() -> Self {
        Self {
            text: "#000000".into(),
            background: "#ffffff".into(),
            background_secondary: "#fafafa".into(),
            surface: "#ffffff".into(),
            muted_text: "#525252".into(),
            border: "#eaeaea".into(),
            code_background: "#0a0a0a".into(),
            code_text: "#ededed".into(),
            highlight_background: "#fde68a".into(),
            highlight_text: "#000000".into(),
        }
    }

    fn dark_default() -> Self {
        Self {
            text: "#ffffff".into(),
            background: "#000000".into(),
            background_secondary: "#0a0a0a".into(),
            surface: "#0a0a0a".into(),
            muted_text: "#888888".into(),
            border: "#262626".into(),
            code_background: "#111111".into(),
            code_text: "#fafafa".into(),
            highlight_background: "#facc15".into(),
            highlight_text: "#000000".into(),
        }
    }

    /// Reads a role by its [`ColorField::key`].
    pub fn get(&self, key: &str) -> Option<&str> {
        match key {
            "text" => Some(&self.text),
            "background" => Some(&self.background),
            "background_secondary" => Some(&self.background_secondary),
            "surface" => Some(&self.surface),
            "muted_text" => Some(&self.muted_text),
            "border" => Some(&self.border),
            "code_background" => Some(&self.code_background),
            "code_text" => Some(&self.code_text),
            "highlight_background" => Some(&self.highlight_background),
            "highlight_text" => Some(&self.highlight_text),
            _ => None,
        }
    }

    fn get_mut(&mut self, key: &str) -> Option<&mut String> {
        match key {
            "text" => Some(&mut self.text),
            "background" => Some(&mut self.background),
            "background_secondary" => Some(&mut self.background_secondary),
            "surface" => Some(&mut self.surface),
            "muted_text" => Some(&mut self.muted_text),
            "border" => Some(&mut self.border),
            "code_background" => Some(&mut self.code_background),
            "code_text" => Some(&mut self.code_text),
            "highlight_background" => Some(&mut self.highlight_background),
            "highlight_text" => Some(&mut self.highlight_text),
            _ => None,
        }
    }
}

/// The light and dark palettes used by the compiled HTML.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColorScheme {
    pub schema_version: u32,
    pub light: Palette,
    pub dark: Palette,
}

impl Default for ColorScheme {
    fn default() -> Self {
        Self {
            schema_version: COLOR_SCHEME_VERSION,
            light: Palette::light_default(),
            dark: Palette::dark_default(),
        }
    }
}

impl ColorScheme {
    /// Validates the version and every role, then normalizes hex values.
    pub fn normalized(mut self) -> Result<Self, String> {
        if self.schema_version != COLOR_SCHEME_VERSION {
            return Err(format!(
                "color scheme version {} is not supported (expected {COLOR_SCHEME_VERSION})",
                self.schema_version
            ));
        }
        for (mode, palette) in [("light", &mut self.light), ("dark", &mut self.dark)] {
            for field in COLOR_FIELDS {
                let value = palette
                    .get_mut(field.key)
                    .expect("every ColorField key is handled by Palette");
                *value =
                    normalize_hex(value).map_err(|e| format!("{mode} {}: {e}", field.label))?;
            }
        }
        self.validate()?;
        Ok(self)
    }

    /// Checks the version and that every role is a valid hex color.
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != COLOR_SCHEME_VERSION {
            return Err(format!(
                "color scheme version {} is not supported (expected {COLOR_SCHEME_VERSION})",
                self.schema_version
            ));
        }
        for (mode, palette) in [("light", &self.light), ("dark", &self.dark)] {
            for field in COLOR_FIELDS {
                let value = palette
                    .get(field.key)
                    .expect("every ColorField key is handled by Palette");
                normalize_hex(value).map_err(|e| format!("{mode} {}: {e}", field.label))?;
            }
        }
        Ok(())
    }

    /// True when this scheme is exactly the built-in light/dark palette.
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }

    /// CSS that overrides the document's color variables. The built-in palette
    /// is only injected when the scheme is non-default, so default exports stay
    /// byte-identical.
    pub fn document_css(&self) -> String {
        let mut out = String::new();
        out.push_str(":root{");
        for field in COLOR_FIELDS {
            let value = self
                .light
                .get(field.key)
                .expect("every ColorField key is handled by Palette");
            write!(out, "{}:{};", field.css_var, value).expect("writing to String cannot fail");
        }
        out.push_str("}\n");
        out.push_str("@media (prefers-color-scheme: dark){:root:not([data-mx-theme=\"light\"]){");
        for field in COLOR_FIELDS {
            let value = self
                .dark
                .get(field.key)
                .expect("every ColorField key is handled by Palette");
            write!(out, "{}:{};", field.css_var, value).expect("writing to String cannot fail");
        }
        out.push_str("}}\n");
        out.push_str(":root[data-mx-theme=\"dark\"]{");
        for field in COLOR_FIELDS {
            let value = self
                .dark
                .get(field.key)
                .expect("every ColorField key is handled by Palette");
            write!(out, "{}:{};", field.css_var, value).expect("writing to String cannot fail");
        }
        out.push_str("}\n");
        out
    }

    /// Loads a JSON color scheme from disk and normalizes it.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let scheme: Self =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        scheme.normalized()
    }

    /// Writes a normalized JSON color scheme to disk.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let path = path.as_ref();
        let normalized = self.clone().normalized()?;
        let mut json = serde_json::to_string_pretty(&normalized).map_err(|e| e.to_string())?;
        json.push('\n');
        std::fs::write(path, json).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// Normalizes `#rgb`, `#rgba`, `#rrggbb`, or `#rrggbbaa` to lowercase.
pub fn normalize_hex(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let hex = trimmed
        .strip_prefix('#')
        .ok_or_else(|| format!("'{raw}' must start with #"))?;
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("'{raw}' contains non-hex characters"));
    }
    let lower = hex.to_ascii_lowercase();
    match lower.len() {
        3 | 4 => {
            let expanded: String = lower.chars().flat_map(|c| [c, c]).collect();
            Ok(format!("#{expanded}"))
        }
        6 | 8 => Ok(format!("#{lower}")),
        n => Err(format!(
            "'{raw}' must have 3, 4, 6, or 8 hex digits, got {n}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_document_stylesheet() {
        let scheme = ColorScheme::default();
        assert!(scheme.is_default());
        assert_eq!(scheme.light.text, "#000000");
        assert_eq!(scheme.light.background, "#ffffff");
        assert_eq!(scheme.light.muted_text, "#525252");
        assert_eq!(scheme.dark.text, "#ffffff");
        assert_eq!(scheme.dark.background, "#000000");
        assert_eq!(scheme.dark.muted_text, "#888888");
        assert!(scheme.document_css().contains("--mx-text:#000000;"));
    }

    #[test]
    fn normalizes_short_and_uppercase_hex() {
        assert_eq!(normalize_hex("#ABC").unwrap(), "#aabbcc");
        assert_eq!(normalize_hex("#AbCd").unwrap(), "#aabbccdd");
        assert_eq!(normalize_hex("#AABBCC").unwrap(), "#aabbcc");
        assert_eq!(normalize_hex(" #AABBCCDD ").unwrap(), "#aabbccdd");
        assert!(normalize_hex("abc").is_err());
        assert!(normalize_hex("#ab").is_err());
        assert!(normalize_hex("#gggggg").is_err());
    }

    #[test]
    fn rejects_bad_versions_and_colors() {
        let scheme = ColorScheme {
            schema_version: 99,
            ..Default::default()
        };
        assert!(scheme.validate().is_err());

        let mut scheme = ColorScheme::default();
        scheme.light.text = "red".into();
        assert!(scheme.validate().is_err());
        assert!(scheme.normalized().is_err());
    }

    #[test]
    fn json_round_trips_and_normalizes() {
        let mut scheme = ColorScheme::default();
        scheme.light.text = "#ABC".into();
        let normalized = scheme.clone().normalized().unwrap();
        assert_eq!(normalized.light.text, "#aabbcc");

        let dir = std::env::temp_dir().join(format!("mathia-colors-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("colors.json");
        normalized.save(&path).unwrap();
        assert_eq!(ColorScheme::load(&path).unwrap(), normalized);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn document_css_has_light_and_dark_rules() {
        let mut scheme = ColorScheme::default();
        scheme.light.text = "#123456".into();
        scheme.dark.background = "#654321".into();
        let css = scheme.document_css();
        assert!(css.contains(":root{--mx-text:#123456;"));
        assert!(css.contains("@media (prefers-color-scheme: dark)"));
        assert!(css.contains(":root[data-mx-theme=\"dark\"]{"));
        assert!(css.contains("--mx-bg:#654321;"));
    }

    #[test]
    fn every_field_key_is_handled() {
        let mut palette = Palette::light_default();
        for field in COLOR_FIELDS {
            assert!(palette.get(field.key).is_some());
            assert!(palette.get_mut(field.key).is_some());
        }
    }
}

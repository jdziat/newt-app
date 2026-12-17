//! Bundled Newt theme JSON presets seeded into the `bevy-ui` themes directory on first launch.

use std::fs;
use std::path::Path;

const BUNDLED_THEMES: &[(&str, &str)] = &[
    (
        "newt-emerald.json",
        include_str!("../../../assets/themes/newt-emerald.json"),
    ),
    (
        "newt-midnight.json",
        include_str!("../../../assets/themes/newt-midnight.json"),
    ),
    (
        "newt-amber.json",
        include_str!("../../../assets/themes/newt-amber.json"),
    ),
    (
        "newt-mono.json",
        include_str!("../../../assets/themes/newt-mono.json"),
    ),
];

/// Writes bundled theme presets into `themes_dir` if they do not already exist,
/// preserving any user customizations for live hot-reload.
pub fn seed_bundled_themes(themes_dir: &Path) {
    if fs::create_dir_all(themes_dir).is_err() {
        return;
    }
    for (filename, contents) in BUNDLED_THEMES {
        let dest = themes_dir.join(filename);
        if !dest.exists() {
            let _ = fs::write(dest, contents);
        }
    }
}

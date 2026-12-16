//! User preferences, kept in `config.json` next to the recent files list
//! (see [`support_file`] for where).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Overrides [`support_dir`], so tests and experiments never touch the real files.
pub const DIR_ENV: &str = "LIGHTWEIGHT_EXCALIDRAW_CONFIG_DIR";

#[derive(Default, Serialize, Deserialize, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    /// Where the window was when the app last changed it.
    pub window: Option<WindowFrame>,
    /// Stroke, fill, font and the other defaults for the next element (`currentItem*`).
    pub style: excalidraw_edit::ItemStyle,
    /// What the Settings window changes.
    pub settings: Settings,
    /// The tabs open when the app last changed them, to reopen on launch.
    pub session: Session,
    /// The drafts New Drawing created (canonical paths). Only these are ever deleted, when closed
    /// empty: the drafts folder can be any folder, with the user's own files in it.
    pub own_drafts: Vec<PathBuf>,
    /// Where the settings are saved; `None` keeps them in memory only (tests).
    #[serde(skip)]
    path: Option<PathBuf>,
}

/// The choices in the Settings window (⌘,).
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Open the window where and as big as it was last time (off: the default size, centred).
    pub remember_window: bool,
    /// Reopen the drawings that were open at quit.
    pub reopen_tabs: bool,
    /// Where New Drawing puts its drafts; `None` is the `drafts` folder in the support folder.
    pub drafts_folder: Option<PathBuf>,
    pub appearance: Appearance,
    pub rendering: Rendering,
    /// Ellipses end in Rough.js' small inward hooks, exactly like excalidraw.com. Off by default:
    /// smooth ends, otherwise the same drawing.
    pub ellipse_hooks: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            remember_window: true,
            reopen_tabs: true,
            drafts_folder: None,
            appearance: Appearance::System,
            rendering: Rendering::default(),
            ellipse_hooks: false,
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Rendering {
    LowMemory,
    #[default]
    Balanced,
    Performance,
}

/// The app's own screens (start screen, tabs, palette); drawings keep their own background.
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    pub fn theme(self) -> eframe::egui::ThemePreference {
        match self {
            Appearance::System => eframe::egui::ThemePreference::System,
            Appearance::Light => eframe::egui::ThemePreference::Light,
            Appearance::Dark => eframe::egui::ThemePreference::Dark,
        }
    }
}

/// The open tabs, in order, and which one was showing.
#[derive(Clone, Default, Serialize, Deserialize, Debug, PartialEq)]
#[serde(default)]
pub struct Session {
    pub tabs: Vec<PathBuf>,
    pub active: usize,
}

impl Config {
    /// Where New Drawing puts drafts.
    pub fn drafts_dir(&self) -> Option<PathBuf> {
        self.settings.drafts_folder.clone().or_else(|| support_file("drafts"))
    }
}

/// The window's content size and, where the platform tells us, its top-left corner, in points.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct WindowFrame {
    pub size: [f32; 2],
    pub position: Option<[f32; 2]>,
}

impl WindowFrame {
    pub const MIN_SIZE: [f32; 2] = [480.0, 360.0];
    const MAX: f32 = 20_000.0;

    /// A frame fit to restore: at least the minimum size, and nowhere absurd.
    pub fn sanitized(self) -> Option<Self> {
        let finite = |v: &[f32]| v.iter().all(|c| c.is_finite() && c.abs() <= Self::MAX);
        if !finite(&self.size) || !self.position.is_none_or(|p| finite(&p)) {
            return None;
        }
        Some(Self {
            size: [self.size[0].max(Self::MIN_SIZE[0]), self.size[1].max(Self::MIN_SIZE[1])],
            position: self.position,
        })
    }
}

impl Config {
    /// Loads the user's settings.
    pub fn load() -> Self {
        support_file("config.json").map_or_else(Self::default, Self::load_from)
    }

    /// Loads settings saved at `path`, falling back to defaults if the file is missing or invalid.
    pub fn load_from(path: PathBuf) -> Self {
        let mut config: Self = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                // Keep the unreadable file; the next save() would otherwise overwrite it for good.
                let _ = std::fs::copy(&path, path.with_extension("json.bad"));
                Self::default()
            }),
            Err(_) => Self::default(),
        };
        config.path = Some(path);
        config
    }

    pub fn save(&self) {
        let Some(path) = &self.path else { return };
        let Ok(json) = serde_json::to_vec_pretty(self) else { return };
        write_atomically(path, &json);
    }
}

/// The folder the app keeps its state in: `~/Library/Application Support/Lightweight Excalidraw`
/// on macOS, `$XDG_CONFIG_HOME/lightweight-excalidraw` (default `~/.config/...`) elsewhere.
fn support_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(DIR_ENV) {
        return Some(PathBuf::from(dir));
    }
    let home = || std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        return Some(home()?.join("Library/Application Support/Lightweight Excalidraw"));
    }
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| home().map(|h| h.join(".config")))?;
    Some(config.join("lightweight-excalidraw"))
}

/// A file in [`support_dir`].
pub(crate) fn support_file(name: &str) -> Option<PathBuf> {
    Some(support_dir()?.join(name))
}

/// Writes through a temporary file and a rename, so a crash never leaves a half-written file.
pub(crate) fn write_atomically(path: &Path, bytes: &[u8]) -> bool {
    if let Some(dir) = path.parent()
        && std::fs::create_dir_all(dir).is_err()
    {
        return false;
    }
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, bytes).is_ok() && std::fs::rename(&temp, path).is_ok()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A fresh empty folder under the system temp dir, removed on drop.
    pub struct TempDir(pub PathBuf);

    impl TempDir {
        pub fn new(tag: &str) -> Self {
            use std::sync::atomic::{AtomicU32, Ordering};
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let dir = std::env::temp_dir().join(format!(
                "lwx-test-{tag}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn round_trips_through_disk() {
        let dir = TempDir::new("config");
        let path = dir.0.join("nested/config.json");
        let mut config = Config::load_from(path.clone());
        assert_eq!(config.window, None);
        config.settings.rendering = Rendering::Performance;
        config.window = Some(WindowFrame { size: [900.0, 700.0], position: Some([40.0, 60.0]) });
        config.save();

        let loaded = Config::load_from(path.clone());
        assert_eq!(loaded.window, config.window);
        assert_eq!(loaded.settings.rendering, Rendering::Performance);
        assert!(!path.with_extension("tmp").exists(), "the temporary file was renamed away");
    }

    #[test]
    fn missing_fields_and_unknown_fields_are_tolerated() {
        let dir = TempDir::new("config-compat");
        let path = dir.0.join("config.json");
        std::fs::write(&path, br#"{"someFutureSetting": 3}"#).unwrap();
        assert_eq!(Config::load_from(path.clone()).settings.rendering, Rendering::Balanced);
        assert_eq!(Config::load_from(path).window, None);
    }

    #[test]
    fn unreadable_config_is_kept_aside_and_defaults_apply() {
        let dir = TempDir::new("config-bad");
        let path = dir.0.join("config.json");
        std::fs::write(&path, b"{ not json").unwrap();
        let config = Config::load_from(path.clone());
        assert_eq!(config.window, None);
        assert_eq!(std::fs::read(path.with_extension("json.bad")).unwrap(), b"{ not json");
    }

    #[test]
    fn window_frames_are_sanitized() {
        let ok = WindowFrame { size: [100.0, 5000.0], position: Some([-30.0, 10.0]) };
        assert_eq!(ok.sanitized().unwrap().size, [480.0, 5000.0]);
        assert!(WindowFrame { size: [f32::NAN, 600.0], position: None }.sanitized().is_none());
        assert!(WindowFrame { size: [800.0, 600.0], position: Some([1e9, 0.0]) }.sanitized().is_none());
    }
}

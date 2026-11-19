//! Files you've opened, most recent first, kept in `recents.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::{support_file, write_atomically};

/// The oldest files are forgotten past this many.
pub const MAX_ENTRIES: usize = 50;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub path: PathBuf,
    /// Unix seconds when the file was last opened.
    pub opened: u64,
}

#[derive(Default)]
pub struct Recents {
    /// Most recently opened first, no path twice.
    entries: Vec<Entry>,
    /// Where the list is saved; `None` keeps it in memory only (tests).
    path: Option<PathBuf>,
}

impl Recents {
    pub fn load() -> Self {
        support_file("recents.json").map_or_else(Self::default, Self::load_from)
    }

    /// Loads the list saved at `path`, starting empty if the file is missing or invalid.
    pub fn load_from(path: PathBuf) -> Self {
        let mut entries: Vec<Entry> =
            std::fs::read(&path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        // Don't trust the file to be tidy: newest first, one entry per path, bounded.
        entries.sort_by_key(|e| std::cmp::Reverse(e.opened));
        let mut seen = std::collections::HashSet::new();
        entries.retain(|e| seen.insert(e.path.clone()));
        entries.truncate(MAX_ENTRIES);
        Self { entries, path: Some(path) }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Records that `path` was opened at `now` (Unix seconds), moving it to the front.
    pub fn visit(&mut self, path: &Path, now: u64) {
        self.entries.retain(|e| e.path != path);
        self.entries.insert(0, Entry { path: path.to_path_buf(), opened: now });
        self.entries.truncate(MAX_ENTRIES);
        self.save();
    }

    /// The file at `from` is now at `to`: keeps its place and time.
    pub fn rename(&mut self, from: &Path, to: &Path) {
        self.entries.retain(|e| e.path != to);
        let Some(entry) = self.entries.iter_mut().find(|e| e.path == from) else { return };
        entry.path = to.to_path_buf();
        self.save();
    }

    /// Forgets `path`.
    pub fn remove(&mut self, path: &Path) {
        let before = self.entries.len();
        self.entries.retain(|e| e.path != path);
        if self.entries.len() != before {
            self.save();
        }
    }

    fn save(&self) {
        let Some(path) = &self.path else { return };
        let Ok(json) = serde_json::to_vec_pretty(&self.entries) else { return };
        write_atomically(path, &json);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::TempDir;

    fn paths(recents: &Recents) -> Vec<&str> {
        recents.entries().iter().map(|e| e.path.to_str().unwrap()).collect()
    }

    #[test]
    fn newest_first_and_reopening_moves_to_the_front_without_duplicates() {
        let mut recents = Recents::default();
        recents.visit(Path::new("/a.excalidraw"), 10);
        recents.visit(Path::new("/b.excalidraw"), 20);
        recents.visit(Path::new("/c.excalidraw"), 30);
        assert_eq!(paths(&recents), ["/c.excalidraw", "/b.excalidraw", "/a.excalidraw"]);

        recents.visit(Path::new("/a.excalidraw"), 40);
        assert_eq!(paths(&recents), ["/a.excalidraw", "/c.excalidraw", "/b.excalidraw"]);
        assert_eq!(recents.entries()[0].opened, 40);
    }

    #[test]
    fn keeps_only_the_newest_fifty() {
        let mut recents = Recents::default();
        for i in 0..(MAX_ENTRIES as u64 + 10) {
            recents.visit(Path::new(&format!("/file{i}.excalidraw")), i);
        }
        assert_eq!(recents.entries().len(), MAX_ENTRIES);
        assert_eq!(paths(&recents)[0], "/file59.excalidraw");
        assert_eq!(*paths(&recents).last().unwrap(), "/file10.excalidraw");
    }

    #[test]
    fn remove_forgets_one_path() {
        let mut recents = Recents::default();
        recents.visit(Path::new("/a"), 1);
        recents.visit(Path::new("/b"), 2);
        recents.remove(Path::new("/a"));
        recents.remove(Path::new("/never-there"));
        assert_eq!(paths(&recents), ["/b"]);
    }

    #[test]
    fn round_trips_through_disk() {
        let dir = TempDir::new("recents");
        let path = dir.0.join("recents.json");
        let mut recents = Recents::load_from(path.clone());
        recents.visit(Path::new("/a.excalidraw"), 100);
        recents.visit(Path::new("/b.excalidraw"), 200);
        recents.remove(Path::new("/a.excalidraw"));
        recents.visit(Path::new("/c.excalidraw"), 300);

        let loaded = Recents::load_from(path);
        assert_eq!(loaded.entries(), recents.entries());
        assert_eq!(paths(&loaded), ["/c.excalidraw", "/b.excalidraw"]);
    }

    #[test]
    fn a_messy_file_is_tidied_on_load() {
        let dir = TempDir::new("recents-messy");
        let path = dir.0.join("recents.json");
        std::fs::write(&path, br#"[{"path":"/old","opened":1},{"path":"/new","opened":9},{"path":"/old","opened":5}]"#)
            .unwrap();
        let loaded = Recents::load_from(path);
        assert_eq!(paths(&loaded), ["/new", "/old"]);
        assert_eq!(loaded.entries()[1].opened, 5);
    }

    #[test]
    fn an_unreadable_file_starts_empty() {
        let dir = TempDir::new("recents-bad");
        let path = dir.0.join("recents.json");
        std::fs::write(&path, b"garbage").unwrap();
        assert!(Recents::load_from(path).entries().is_empty());
    }
}

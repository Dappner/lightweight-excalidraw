//! Unit tests of the editing core. Fixtures live in `tests/fixtures` at the repository root.

mod clipboard;
mod editing;
mod frames;
mod grid;
mod groups;
mod image;
mod links;
mod reference;
mod roundtrip;

use std::path::{Path, PathBuf};

/// Every `.excalidraw` fixture.
pub(crate) fn fixtures() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    let mut out = Vec::new();
    for dir in [root.clone(), root.join("synthetic")] {
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "excalidraw"))
            .collect();
        files.sort();
        out.extend(files);
    }
    assert!(out.len() >= 7, "fixtures not found");
    out
}

pub(crate) fn fixture(name: &str) -> PathBuf {
    fixtures().into_iter().find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().contains(name))).unwrap()
}

//! Whether a path is inside a test's world, by where it leads and not by how it is written.
//! Shared by the worlds (`worlds.rs`) and by the stand-in that makes files (`wsfake.rs`), so
//! that neither can take for inside what the other would refuse.

use std::io::ErrorKind;
use std::path::{Component, Path};

/// Whether `path` is inside `world`, links followed (on Windows junctions too). The nearest
/// ancestor that is there, by its own metadata, decides: resolved, it is under the world's own
/// resolved path; and nothing in `path` climbs (`..`). A link that is there and cannot be
/// resolved, because its target is not, is outside: a write through it would make that target,
/// wherever it is. So is whatever cannot be looked at.
pub fn inside(world: &Path, path: &Path) -> bool {
    let Ok(world) = world.canonicalize() else {
        return false;
    };
    if path.components().any(|part| part == Component::ParentDir) {
        return false;
    }
    let mut existing = path;
    loop {
        match existing.symlink_metadata() {
            Ok(_) => {
                return existing
                    .canonicalize()
                    .is_ok_and(|real| real.starts_with(&world));
            }
            Err(error)
                if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {}
            Err(_) => return false,
        }
        match existing.parent() {
            Some(parent) => existing = parent,
            None => return false,
        }
    }
}

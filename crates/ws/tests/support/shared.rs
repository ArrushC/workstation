//! What the worlds (`worlds.rs`) and the stand-in that runs in them (`wsfake.rs`, a program of
//! its own) must agree on: what is inside a world, and which worlds give a program nothing of
//! this machine's environment.

use std::io::ErrorKind;
use std::path::{Component, Path};

/// A file in a world's root: its programs are given nothing of this process's environment
/// (`provision.rs`, which looks at each command for that). Only in a world so marked does
/// `wsfake` write a whole environment down; it goes by the mark, and cannot know whose
/// variables it was given.
pub const FROM_NOTHING: &str = "environment-from-nothing";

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

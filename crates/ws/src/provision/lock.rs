//! The lock of a merge of the Claude settings: `claude-settings.lock`, in `ws`'s state directory.
//!
//! It is taken as the workspace registry's is (`workspace::lock`: the state directory
//! established, 10 s at most, no way past, the two looks once it is held), and it is another
//! lock: another file, other words, and another type, so that neither lets anybody write what is
//! the other's. One thread holds one of the two at a time.
//!
//! **The two looks are made again at every write** (`guarding`), also where only the record
//! changes: before the new bytes are written into a temporary file, and right before that takes
//! the old one's place. The lock file's name still leads to the file that is held, and the
//! configured state directory to the one that was established. If not, nothing is written, then
//! or later under this lock: another `ws` may hold the one that is there now, or the record would
//! be written where nobody looks for it. `Folder::narrow`, `remove` and `open_private` have no
//! place for the looks: who calls them under the lock asks `still` first.
//!
//! **What stays open.** The looks and the write are several calls. A lock file that is removed or
//! replaced, or a state directory that is pointed elsewhere, between them is not seen by that
//! write, only by the next. (Windows refuses to remove, rename or replace the lock file while it
//! is held.) And the lock is between programs that take it: an editor, Claude Code or an older
//! `ws` does not, and the last look at the file itself is all that there is against those. The
//! last looks at the lock come after that one, and make the time in which a change by such a
//! program is lost longer by three looks at a path. Two `ws` with different state directories
//! have two locks (and two records), and do not wait for each other.

use std::cell::OnceCell;
use std::path::Path;
use std::time::Duration;

use super::folder::Stage;
use crate::workspace::lock::{Guard, Which, take_as};

const SETTINGS: Which = Which {
    name: "claude-settings.lock",
    whose: "the Claude settings'",
    doing: "merging the Claude settings",
    without: "settings are not written without their lock",
};

/// How long another merge is waited for, at most.
const BOUND: Duration = Duration::from_secs(10);

/// The lock, held until this is dropped.
#[derive(Debug)]
pub struct Locked {
    guard: Guard,
    /// Why it protects nothing any more, once that was seen.
    lost: OnceCell<String>,
}

/// The lock in this state directory, which is made when it is not there. Every refusal says that
/// nothing was changed.
pub fn take(state: &Path) -> Result<Locked, String> {
    take_within(state, BOUND, &mut |_| {})
}

/// `take`, within `bound`; `after` is told the lock file's path each time it is locked, before
/// it is looked at.
fn take_within(
    state: &Path,
    bound: Duration,
    after: &mut dyn FnMut(&Path),
) -> Result<Locked, String> {
    let lost = OnceCell::new();
    take_as(&SETTINGS, state, bound, after).map(|guard| Locked { guard, lost })
}

impl Locked {
    /// The state directory that the lock is in, with no link on the way to it.
    pub fn state(&self) -> &Path {
        self.guard.established()
    }

    /// Whether the lock still protects what is written under it: an error says why not. Once it
    /// did not, it never does again: another `ws` may have been here meanwhile. A look that fails
    /// counts as one that found something else, which is therefore not said as a fact.
    pub fn still(&self) -> Result<(), String> {
        if let (None, Err(why)) = (self.lost.get(), self.guard.still()) {
            let _ = self.lost.set(format!("{why}, or cannot be looked at"));
        }
        self.lost.get().cloned().map_or(Ok(()), Err)
    }

    /// `at` for a write under the lock (`Folder::replace`, `set_mode`): with `still` before
    /// anything is written, and again after the last look at the file, before the step that puts
    /// the new one in its place (only the look at the new file's own name comes after it).
    pub fn guarding(
        &self,
        at: &mut dyn FnMut(Stage, &str) -> Result<(), String>,
    ) -> impl FnMut(Stage, &str) -> Result<(), String> {
        move |stage, name| {
            at(stage, name)?;
            match stage {
                Stage::Made | Stage::Looked => self.still(),
                _ => Ok(()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::path::PathBuf;
    use std::time::Instant;

    use super::super::folder::{Folder, Put};
    use super::*;
    use crate::core::owned::OwnedDir;
    use crate::workspace::lock as registry;

    const SHORT: Duration = Duration::from_millis(100);

    /// A directory of the test's own, and in it the state directory, which is not made.
    fn scratch() -> (OwnedDir, PathBuf) {
        let root = OwnedDir::make("ws-settings-lock-").unwrap();
        let state = root.path().join("state");
        (root, state)
    }

    /// The file at `path` locked by somebody else.
    fn holder(path: &Path) -> File {
        let mut open = std::fs::OpenOptions::new();
        let file = open.read(true).write(true).create(true).truncate(false);
        let file = file.open(path).unwrap();
        file.try_lock().unwrap();
        file
    }

    /// What becomes of `record.json` in `dir`, written under the lock; `at` as for `replace`.
    fn written(
        locked: &Locked,
        dir: &Path,
        at: &mut dyn FnMut(Stage, &str) -> Result<(), String>,
    ) -> Put {
        let folder = Folder::open_private(dir).unwrap();
        let was = folder.look("record.json", 100).unwrap();
        folder
            .replace("record.json", &was, b"new", 0o600, &mut locked.guarding(at))
            .unwrap()
    }

    fn nothing(_: Stage, _: &str) -> Result<(), String> {
        Ok(())
    }

    #[test]
    fn it_is_a_lock_of_its_own() {
        let (root, state) = scratch();
        let locked = take(&state).unwrap();
        assert!(state.join("claude-settings.lock").is_file());
        assert!(!state.join(registry::NAME).exists());
        assert_eq!(locked.still(), Ok(()));
        // Neither waits for the other. (Another thread is as another program.)
        let other = state.clone();
        std::thread::spawn(move || {
            let started = Instant::now();
            let guard = registry::take(&other).unwrap();
            assert!(started.elapsed() < Duration::from_secs(5));
            assert_eq!(guard.lock_file().parent(), Some(guard.established()));
        })
        .join()
        .unwrap();
        assert_eq!(locked.still(), Ok(()));
        assert!(matches!(
            written(&locked, &locked.state().join("own"), &mut nothing),
            Put::Done(_)
        ));
        drop(locked);
        drop(holder(&state.join("claude-settings.lock")));
        assert!(root.remove().complete());
    }

    #[test]
    fn another_merge_is_waited_for_and_named() {
        assert_eq!(BOUND, Duration::from_secs(10));
        let (root, state) = scratch();
        std::fs::create_dir(&state).unwrap();
        let lock = state.join("claude-settings.lock");
        let held = holder(&lock);
        let started = Instant::now();
        let why = take_within(&state, SHORT, &mut |_| {}).unwrap_err();
        assert!(started.elapsed() >= SHORT);
        assert_eq!(
            why,
            format!(
                "another ws has been merging the Claude settings for 100 ms: it holds the lock \
                 file {}. Nothing was changed; try again. A ws that was stopped (Ctrl-Z) holds \
                 it until it is resumed or ended",
                lock.display()
            )
        );
        let letting_go = std::thread::spawn(move || {
            std::thread::sleep(SHORT);
            drop(held);
        });
        drop(take(&state).unwrap());
        letting_go.join().unwrap();
        // What is no lock file is refused at once, in the settings' words.
        std::fs::remove_file(&lock).unwrap();
        std::fs::create_dir(&lock).unwrap();
        let why = take(&state).unwrap_err();
        assert!(
            why.starts_with("the Claude settings' lock file (") && why.contains("is a directory"),
            "{why}"
        );
        assert!(root.remove().complete());
    }

    /// What the caller does at a stage comes before the look at the lock. (That this look comes
    /// after the one at the settings: `provision_ownership`'s
    /// `the_lock_is_looked_at_after_the_settings`.)
    #[test]
    fn the_lock_is_looked_at_after_what_the_caller_does() {
        let (root, state) = scratch();
        let locked = take(&state).unwrap();
        let mut stages = Vec::new();
        let answer = written(&locked, &state.join("own"), &mut |stage, _| {
            stages.push(stage);
            Ok(())
        });
        assert!(matches!(answer, Put::Done(_)));
        let all = [Stage::Made, Stage::Written, Stage::Looked, Stage::Placed];
        assert_eq!(stages, all);
        // What the caller says first counts.
        let answer = written(&locked, &state.join("own"), &mut |stage, _| match stage {
            Stage::Looked => Err("not now".into()),
            _ => Ok(()),
        });
        assert!(matches!(answer, Put::Stopped(why) if why == "not now"));
        drop(locked);
        assert!(root.remove().complete());
    }

    /// The lock file is gone, or is another one that another `ws` holds: what is written after
    /// that, though it is only the record, is not. (`before`: it happens before the write begins,
    /// or as late as it can be seen.)
    #[cfg(unix)]
    #[test]
    fn nothing_is_written_under_a_lock_that_was_taken_away() {
        for replaced in [false, true] {
            for before in [false, true] {
                let (root, state) = scratch();
                let locked = take(&state).unwrap();
                let own = state.join("own");
                assert!(matches!(written(&locked, &own, &mut nothing), Put::Done(_)));
                std::fs::write(own.join("record.json"), "old").unwrap();
                let lock = state.join("claude-settings.lock");
                let mut second = None;
                let mut take_away = || {
                    std::fs::remove_file(&lock).unwrap();
                    if replaced {
                        // Another `ws` makes a new one, and has it at once.
                        let state = state.clone();
                        let other = std::thread::spawn(move || take(&state).map(drop));
                        other.join().unwrap().unwrap();
                        second = Some(holder(&lock));
                    }
                };
                if before {
                    take_away();
                }
                let mut reached = Vec::new();
                let answer = written(&locked, &own, &mut |stage, _| {
                    reached.push(stage);
                    if stage == Stage::Looked && !before {
                        take_away();
                    }
                    Ok(())
                });
                // (When it is known before, the new bytes are not even in a temporary file.)
                let all = [Stage::Made, Stage::Written, Stage::Looked];
                assert_eq!(reached, all[..if before { 1 } else { 3 }]);
                let Put::Stopped(why) = answer else {
                    panic!("{replaced} {before}: {answer:?}");
                };
                assert!(
                    why.starts_with("the Claude settings' lock file (")
                        && why.ends_with(
                            ") was removed or replaced while it was held, or cannot be looked at"
                        ),
                    "{why}"
                );
                assert_eq!(std::fs::read(own.join("record.json")).unwrap(), b"old");
                assert_eq!(std::fs::read_dir(&own).unwrap().count(), 1);
                assert_eq!(second.is_some(), replaced);
                // Letting go of the old one leaves the new one held.
                drop(locked);
                if replaced {
                    let state = state.clone();
                    let other = std::thread::spawn(move || {
                        take_within(&state, SHORT, &mut |_| {}).map(drop)
                    });
                    assert!(other.join().unwrap().is_err());
                }
                drop(second);
                assert!(root.remove().complete());
            }
        }
    }

    /// On Windows it cannot be: the file stays while it is held.
    #[cfg(windows)]
    #[test]
    fn a_lock_that_is_held_cannot_be_taken_away() {
        let (root, state) = scratch();
        let locked = take(&state).unwrap();
        let lock = state.join("claude-settings.lock");
        let answer = written(&locked, &state.join("own"), &mut |stage, _| {
            if stage == Stage::Looked {
                assert!(std::fs::remove_file(&lock).is_err());
                assert!(std::fs::rename(&lock, state.join("other")).is_err());
            }
            Ok(())
        });
        assert!(matches!(answer, Put::Done(_)), "{answer:?}");
        assert_eq!(locked.still(), Ok(()));
        drop(locked);
        assert!(root.remove().complete());
    }

    /// A state directory that is a link (on Windows a junction) is followed, once. Pointed
    /// elsewhere while the lock is held, nothing more is written, in neither place.
    #[test]
    fn nothing_is_written_once_the_state_directory_leads_elsewhere() {
        let (root, link) = scratch();
        let (one, two) = (root.path().join("one"), root.path().join("two"));
        for dir in [&one, &two] {
            std::fs::create_dir(dir).unwrap();
        }
        point(&link, &one);
        let locked = take(&link).unwrap();
        assert!(one.join("claude-settings.lock").is_file());
        let own = locked.state().join("own");
        assert!(matches!(written(&locked, &own, &mut nothing), Put::Done(_)));
        std::fs::write(own.join("record.json"), "old").unwrap();
        let answer = written(&locked, &own, &mut |stage, _| {
            if stage == Stage::Looked {
                unpoint(&link);
                point(&link, &two);
            }
            Ok(())
        });
        let Put::Stopped(why) = answer else {
            panic!("{answer:?}");
        };
        assert!(why.contains(") no longer leads to "), "{why}");
        assert_eq!(std::fs::read(own.join("record.json")).unwrap(), b"old");
        assert_eq!(std::fs::read_dir(&own).unwrap().count(), 1);
        assert_eq!(std::fs::read_dir(&two).unwrap().count(), 0);
        // Pointed back: what was lost once stays lost.
        unpoint(&link);
        point(&link, &one);
        assert_eq!(locked.still(), Err(why.clone()));
        let answer = written(&locked, &own, &mut nothing);
        assert!(
            matches!(&answer, Put::Stopped(again) if *again == why),
            "{answer:?}"
        );
        assert_eq!(std::fs::read(own.join("record.json")).unwrap(), b"old");
        drop(locked);
        unpoint(&link);
        assert!(root.remove().complete());
    }

    #[cfg(unix)]
    fn point(link: &Path, to: &Path) {
        std::os::unix::fs::symlink(to, link).unwrap();
    }

    #[cfg(unix)]
    fn unpoint(link: &Path) {
        std::fs::remove_file(link).unwrap();
    }

    #[cfg(windows)]
    fn point(link: &Path, to: &Path) {
        let mut command = std::process::Command::new("cmd");
        let made = command.args(["/d", "/c", "mklink", "/j"]).arg(link).arg(to);
        assert!(made.output().unwrap().status.success());
    }

    #[cfg(windows)]
    fn unpoint(link: &Path) {
        // (The junction itself: what it leads to stays.)
        std::fs::remove_dir(link).unwrap();
    }
}

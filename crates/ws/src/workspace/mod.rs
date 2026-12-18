//! Project workspaces: `ws open` and `ws resume`.
//!
//! - `discover`: the one model of a project and how projects are found (completion and
//!   `ws open` both take theirs from it).
//! - `identity`: a workspace's session name, which is a contract (the registry's keys,
//!   herdr-core's terminal names, `ws resume`'s note files), and where that name is
//!   established to be the one earlier versions gave.
//! - `sessions`: what holds workspaces on this host and which are live: leniently for
//!   what is shown, strictly (known or not known) for what is acted on.
//! - `args`: `ws open`'s command line, read as the Python's parser reads it, all of it.
//! - `select`: which project an open is of (a word, or a picker's row).
//! - `prefs`: `projects.toml`'s template, and a project's preferences typed before they
//!   are acted on.
//! - `json` (`core::json`, shared with the run records), `registry`: the workspace
//!   registry, read whole or not rewritten, written as the Python wrote it, and only under
//!   `lock`: the registry's lock and the state directory it is taken in (stage 2.6d).
//! - `layout`: a zellij layout with a project's startup commands put into it.
//! - `plan` (and its child `execute`): an open decided whole, then carried out; nothing
//!   reaches the executor but a plan `plan::validate` made.
//! - `open`: the command, and `open_project`, the one way a chosen project is opened.
//! - `resume`: `ws resume`, which lists projects and opens the one picked through
//!   `open_project`.
//! - `shlex`: a startup command split into words, as the Python's `shlex.split` does.

pub mod args;
pub mod discover;
pub mod identity;
pub use crate::core::json;
pub mod layout;
pub mod lock;
pub mod open;
pub mod plan;
pub mod prefs;
pub mod registry;
pub mod resume;
pub mod select;
pub mod sessions;
pub mod shlex;
pub(crate) mod unicode;

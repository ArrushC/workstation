//! Project workspaces.
//!
//! - `discover`: the one model of a project and how projects are found (stage 2.1;
//!   completion and `ws open` both take theirs from it).
//! - `identity`: a workspace's session name, which is a contract: the registry's keys,
//!   herdr-core's terminal names and `ws resume`'s note files are made from it.
//! - `sessions`: what holds workspaces on this host and which are live.
//! - `args`: `ws open`'s command line, read as the Python's parser reads it.
//! - `open`: what `ws open` does. In stage 2.4a only its three read-only forms (`--list`,
//!   `--names`, `--preview`); every other form is still the Python's.
//! - `shlex`: a startup command from `projects.toml` split into words, as the Python's
//!   `shlex.split` splits it (shown in a preview; nothing here runs one).
//!
//! - `json`, `registry`: the workspace registry, read strictly and written as the Python
//!   writes it (stage 2.4b).
//!
//! Until `open` is native (stage 2.4b's last step) nothing here is reached by a command
//! that writes: the registry's writer is called by tests only.

pub mod args;
pub mod discover;
pub mod identity;
pub mod json;
pub mod layout;
pub mod open;
pub mod plan;
pub mod prefs;
pub mod registry;
pub mod select;
pub mod sessions;
pub mod shlex;

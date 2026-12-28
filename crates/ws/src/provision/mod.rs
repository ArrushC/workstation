//! Provisioning (phase 3): what a host is given beside its dotfiles. The first part is Claude
//! Code's settings file, `ws claude-settings` (`settings`).

pub mod command;
pub mod folder;
pub mod guards;
pub mod lock;
pub mod outcome;
pub mod rules;
pub mod settings;
pub mod transaction;

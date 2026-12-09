//! `ws [words]`: the searchable palette over the catalogue.
//!
//! The picker is given numbered rows and hands back a number: the action run is the one
//! offered under that number in this call, looked up here, and nothing fzf printed is ever
//! looked up by name or run. Esc and Ctrl-C change nothing. What is then done with the
//! action is `dispatch`'s, which validates it first.

use std::ffi::OsString;
use std::process::ExitCode;

use super::catalog::{Action, Catalogue, Places, write_out};
use super::{dispatch, preview};
use crate::core::fs::Scratch;
use crate::core::{paths, process, term};
use crate::ui::{self, Fzf, Row};

const HEADER: &str = "Search by what you want to do (python, rebuild, ssh, clipboard, update, dotfiles...).  Enter: run  Esc: cancel";

/// The catalogue, with what is wrong with it said on stderr; or the exit status to leave
/// with when it cannot be read at all.
pub(crate) fn catalogue() -> Result<Catalogue, ExitCode> {
    let catalogue = Catalogue::load().map_err(|why| {
        eprintln!("ws: {why}");
        ExitCode::FAILURE
    })?;
    for problem in &catalogue.problems {
        eprintln!("ws: actions.toml: {problem}");
    }
    // What an action runs names the home (`mise -C <home> …`).
    if let Err(error) = paths::home() {
        eprintln!("ws: {error}");
        return Err(ExitCode::FAILURE);
    }
    Ok(catalogue)
}

/// A row of the picker: the kind, the title, the description and the words it is found by.
fn row(action: &Action, catalogue: &Catalogue, color: bool) -> String {
    let (tag, style) = match action.kind.as_str() {
        "read" => ("read", "32"),
        "change" => ("change", "33"),
        "open" => ("open", "35"),
        "info" => ("info", "34"),
        _ => ("?", "31"),
    };
    format!(
        "{} {}  {}  {}",
        term::paint(&format!("{tag:<6}"), style, color),
        action.title,
        term::paint(&action.desc, "2", color),
        term::paint(&catalogue.search_words(action).join(" "), "2", color)
    )
}

/// This program, as fzf should call it back for a preview.
pub(crate) fn preview_command(directory: &std::path::Path) -> Option<Vec<String>> {
    let me = std::env::current_exe().ok()?;
    Some(vec![
        me.to_string_lossy().into_owned(),
        "_preview".to_string(),
        directory.to_string_lossy().into_owned(),
    ])
}

/// Write one preview per row, named by the row's number.
pub(crate) fn write_previews(directory: &std::path::Path, texts: &[String]) -> std::io::Result<()> {
    for (n, text) in texts.iter().enumerate() {
        std::fs::write(directory.join(format!("{n}.txt")), text)?;
    }
    Ok(())
}

pub fn main(words: &[OsString]) -> ExitCode {
    let words: Vec<String> = words
        .iter()
        .map(|word| word.to_string_lossy().into_owned())
        .collect();
    let catalogue = match catalogue() {
        Ok(catalogue) => catalogue,
        Err(code) => return code,
    };
    let offered = catalogue.offered(true);
    let places = Places::here();
    if !term::interactive() || process::which("fzf").is_none() {
        // With no terminal to pick at, or no fzf: what would have been offered, as lines.
        return write_out(&catalogue.listing(&offered, &words, &places));
    }
    // An id is looked for among everything there is, offered here or not: one that is
    // also another action's (on another OS, say) is not run.
    let mut all = catalogue.actions.clone();
    all.extend(
        offered
            .iter()
            .filter(|action| action.origin != super::catalog::Origin::Curated)
            .cloned(),
    );

    let chosen = {
        let scratch = match Scratch::new("ws-palette-") {
            Ok(scratch) => scratch,
            Err(error) => {
                term::fail(&format!("no scratch directory for the previews: {error}"));
                return ExitCode::FAILURE;
            }
        };
        let previews: Vec<String> = offered
            .iter()
            .map(|action| preview::of(action, &all, &catalogue, &places))
            .collect();
        let command = match write_previews(&scratch.0, &previews) {
            Ok(()) => preview_command(&scratch.0).unwrap_or_default(),
            Err(_) => Vec::new(), // a picker without previews is still a picker
        };
        let color = term::color_on_stdout();
        let rows: Vec<String> = offered
            .iter()
            .map(|action| row(action, &catalogue, color))
            .collect();
        let how = Fzf {
            prompt: "ws>",
            header: HEADER,
            preview: &command,
            preview_window: "down,40%,wrap",
            query: &words.join(" "),
            ..Fzf::default()
        };
        ui::fzf_row(&rows, &how)
        // The previews go here, before anything is run: a process that takes this one's
        // place (`process::hand_over`) would leave them behind.
    };
    match chosen {
        Row::Nothing => ExitCode::SUCCESS,
        Row::Chosen(n) => dispatch::run(&offered[n], &all),
        Row::NotOffered(what) => {
            let shown: String = what
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .take(80)
                .collect();
            term::fail(&format!(
                "the picker answered {shown:?}, which is not one of the rows it was given: nothing ran"
            ));
            ExitCode::FAILURE
        }
    }
}

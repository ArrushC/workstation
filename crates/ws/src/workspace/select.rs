//! Which project an open is of: the one a word names, or the one a person picks.
//!
//! Read-only. zoxide and the session holder are only asked what they have, and a picker
//! only shows. What comes back from a picker is the number of a row this call offered
//! (`ui::fzf_row`), and the project is the one that was offered at that row: text a
//! picker printed is never looked up as a path (the Python opened whatever path came
//! back, offered or not).

use std::ffi::OsString;
use std::path::Path;

use super::args::Open;
use super::discover::{self, Project};
use super::open::{self, Named, Resolved};
use super::sessions;
use crate::core::{fs, term};
use crate::ui;

/// What choosing came to.
pub enum Selected {
    /// A project, and the word that named it when that word is a path that is there.
    Project(Box<Project>, Option<OsString>),
    /// Nothing to open: said already, with this exit status (a list was printed, the
    /// picker was left, nothing matched).
    Done(u8),
}

/// The project `open` is of.
pub fn choose(open: &Open, prefs: &toml::Table) -> Result<Selected, String> {
    // (One look at the registry for what there is to choose from: it waits for a writer that is
    // replacing it.)
    let opened = super::registry::opened();
    let incomplete = opened.clone().err();
    let projects = open::named(discover::discover(prefs, opened.unwrap_or_default()))?;
    // (An empty word is no word, as the Python takes it.)
    let Some(word) = open.project.as_deref().filter(|word| !word.is_empty()) else {
        return pick(projects, "", incomplete);
    };
    let found = open::resolve(word, &projects);
    // (Without the registry's entries it cannot be told which project a word names.)
    let is_a_choice = matches!(&found, Resolved::Among(some) if !some.is_empty());
    if let Some(why) = incomplete.as_ref().filter(|_| !is_a_choice) {
        return Err(format!("nothing was opened, because {why}"));
    }
    match found {
        Resolved::One(project) => {
            let as_path = if word.starts_with('~') {
                discover::expand(word)
            } else {
                Path::new(word).to_path_buf()
            };
            let asked = as_path.is_dir().then(|| OsString::from(word));
            Ok(Selected::Project(Box::new(project), asked))
        }
        Resolved::Among(candidates) if candidates.is_empty() => {
            term::fail(&format!(
                "no project matches {} (a path works too)",
                super::args::python_repr(word)
            ));
            Ok(Selected::Done(1))
        }
        Resolved::Among(candidates) => pick(open::named(candidates)?, word, incomplete),
    }
}

/// A picker's row for a project: its state, its label, where it is, its branch.
fn row(named: &Named, state: &str, color: bool) -> String {
    let (tag, style) = match state {
        "running" => ("running", "32"),
        "current" => ("here", "32"),
        "exited" => ("exited", "33"),
        _ => ("", "2"),
    };
    let project = &named.project;
    let extra = if project.linked() {
        format!("worktree {}", project.branch)
    } else {
        project.branch.clone()
    };
    format!(
        "{} {:<28} {}  {}",
        term::paint(&format!("{tag:<8}"), style, color),
        project.label().to_string_lossy(),
        term::paint(&discover::tilde(&project.path), "2", color),
        term::paint(&extra, "2", color)
    )
}

/// One of `projects`, picked by a person; or, with nobody to ask or no fzf, the list. `incomplete`:
/// why it has to be called so, if it has to be.
fn pick(projects: Vec<Named>, query: &str, incomplete: Option<String>) -> Result<Selected, String> {
    let is_a_list = !term::interactive() || crate::core::process::which("fzf").is_none();
    match incomplete {
        Some(why) if is_a_list => term::warn(&why),
        Some(why) => return Err(format!("nothing was opened, because {why}")),
        None => {}
    }
    let live = sessions::sessions();
    let projects = open::ordered(projects, &live, &open::opened());
    if projects.is_empty() {
        let _ = crate::palette::catalog::write_out(
            "ws: no projects found. Add roots in projects.toml (ws open --prefs), or cd into \
             one once so zoxide knows it.\n",
        );
        return Ok(Selected::Done(0));
    }
    if is_a_list {
        let mut out = String::new();
        for named in &projects {
            out.push_str(&format!(
                "{:<30} {}\n",
                named.project.label().to_string_lossy(),
                named.project.path.display()
            ));
        }
        let _ = crate::palette::catalog::write_out(&out);
        return Ok(Selected::Done(0));
    }
    let color = term::color_on_stdout();
    let rows: Vec<String> = projects
        .iter()
        .map(|named| row(named, sessions::state_of(&live, &named.session), color))
        .collect();
    // What the picker shows beside a row is worked out when it is asked for (it asks
    // mise about the project): each row's project is written down by the row's number,
    // and `ws _preview` reads that and nothing a row itself says.
    let scratch = fs::Scratch::new("ws-open").map_err(|error| error.to_string())?;
    for (n, named) in projects.iter().enumerate() {
        let file = scratch.0.join(format!("{n}.workspace"));
        std::fs::write(&file, named.project.path.as_os_str().as_encoded_bytes())
            .map_err(|error| error.to_string())?;
    }
    let preview = crate::palette::picker::preview_command(&scratch.0).unwrap_or_default();
    let chosen = ui::fzf_row(
        &rows,
        &ui::Fzf {
            prompt: "project>",
            header: "Enter: open (attach, resurrect or create)   Esc: cancel",
            preview: &preview,
            query,
            ..Default::default()
        },
    );
    // Gone before anything is opened.
    drop(scratch);
    match chosen {
        ui::Row::Chosen(n) => {
            let project = projects.into_iter().nth(n).expect("a row that was offered");
            Ok(Selected::Project(Box::new(project.project), None))
        }
        ui::Row::Nothing => Ok(Selected::Done(0)),
        ui::Row::NotOffered(what) => {
            let shown: String = what.chars().filter(|c| !c.is_control()).take(80).collect();
            term::fail(&format!(
                "the picker answered with something that is not one of the rows it was \
                 given ({shown:?}): nothing was opened"
            ));
            Ok(Selected::Done(1))
        }
    }
}

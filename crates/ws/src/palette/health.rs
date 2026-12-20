//! `ws health`: run the health report, then offer the repair action of each row that
//! failed or warned. The report itself is the `health` mise task and stays one (phase 5);
//! this reads the rows it writes to the file named by `WS_HEALTH_ROWS`, one per line:
//! `status<TAB>name<TAB>detail`, of which `bad` and `warn` are offered.
//!
//! A repair is a catalogue action that names the row in its `fixes`. It is chosen from the
//! catalogue by the row's name, offered under the row's number, and run by `dispatch` like
//! any other pick: validated first, and asked about when it changes anything.

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, ExitCode};

use super::catalog::{Action, Catalogue, Places, say, splitlines};
use super::{dispatch, picker, preview};
use crate::core::fs::Scratch;
use crate::core::{process, term};
use crate::ui::{self, Fzf, Row};

const USAGE: &str = "usage: ws health [--report]";

/// A row of the report that wants attention.
#[derive(Debug, PartialEq, Eq)]
struct Finding {
    bad: bool,
    name: String,
    detail: String,
}

/// The rows to offer, from what the report wrote.
fn findings(rows: &str) -> Vec<Finding> {
    splitlines(rows)
        .into_iter()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let (status, name, detail) = (parts.next()?, parts.next()?, parts.next()?);
            matches!(status, "bad" | "warn").then(|| Finding {
                bad: status == "bad",
                name: name.to_string(),
                detail: detail.to_string(),
            })
        })
        .collect()
}

/// The action that repairs a row: the first that names it in `fixes`. Drift that is only
/// dotfiles (the row says so) is reconcile's: the first action that fixes `dotfiles`.
fn repair<'a>(finding: &Finding, actions: &'a [Action]) -> Option<&'a Action> {
    let fixing = |row: &str| {
        actions
            .iter()
            .find(|action| action.fixes.iter().any(|f| f == row))
    };
    if finding.detail.contains("dotfiles-only") || finding.detail.contains("ws reconcile") {
        return fixing("dotfiles").or_else(|| fixing(&finding.name));
    }
    fixing(&finding.name)
}

fn mise_health() -> Option<Command> {
    let argv = process::mise_argv(["run", "health"]).ok()?;
    let mut command = Command::new(&argv[0]);
    command.args(&argv[1..]);
    // mise and what it starts inherit nothing of the old hand-off (legacy sanitisation).
    for name in crate::core::process::LEGACY_HAND_OFF_ENV {
        command.env_remove(name);
    }
    Some(command)
}

pub fn main(args: &[OsString]) -> ExitCode {
    match args {
        [] => {}
        [one] if one == "--help" || one == "-h" => {
            say(&format!(
                "{USAGE}\nInteractive health findings and repairs; --report runs the mise health task only."
            ));
            return ExitCode::SUCCESS;
        }
        [one] if one == "--report" => {
            return match mise_health() {
                Some(command) => process::hand_over(command, Path::new("mise")),
                None => no_home(),
            };
        }
        _ => {
            eprintln!("ws: {USAGE}");
            return ExitCode::from(2);
        }
    }
    if cfg!(windows) {
        say(
            "The health report is Linux-only. On Windows: mise doctor, wss, mise bootstrap status --missing.",
        );
        return ExitCode::SUCCESS;
    }

    // The report, with a file of its own to write its rows to.
    let (status, rows) = {
        let Ok(scratch) = Scratch::new("ws-health-") else {
            term::fail("no scratch directory for the report's rows");
            return ExitCode::FAILURE;
        };
        let file = scratch.0.join("rows.tsv");
        let Some(mut command) = mise_health() else {
            return no_home();
        };
        let status = match command.env("WS_HEALTH_ROWS", &file).status() {
            Ok(status) => process::exit_code(status),
            Err(error) => {
                eprintln!("ws: could not start mise: {error}");
                ExitCode::from(process::NOT_FOUND)
            }
        };
        let rows = std::fs::read(&file)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_default();
        (status, rows)
    };
    let findings = findings(&rows);
    if findings.is_empty() {
        say(if status == ExitCode::SUCCESS {
            "health: nothing to fix"
        } else {
            "health: the report failed before listing its rows"
        });
        return status;
    }

    // What is wrong with the catalogue's entries is the palette's to say, as before: here a
    // faulty repair is shown as not run, and refused if picked.
    let catalogue = match Catalogue::load() {
        Ok(catalogue) => catalogue,
        Err(why) => {
            eprintln!("ws: {why}");
            return ExitCode::FAILURE;
        }
    };
    let actions = catalogue.offered(false);
    let repairs: Vec<Option<&Action>> = findings
        .iter()
        .map(|finding| repair(finding, &actions))
        .collect();
    let color = term::color_on_stdout();
    let rows: Vec<String> = findings
        .iter()
        .zip(&repairs)
        .map(|(finding, fix)| {
            let mark = if finding.bad {
                term::paint("x", "31", color)
            } else {
                term::paint("!", "33", color)
            };
            let what = match fix {
                Some(action) => format!("-> {}", action.title),
                None => term::paint("(no repair action: see the row's hint)", "2", color),
            };
            format!(
                "{mark} {}: {what}  {}",
                finding.name,
                term::paint(&finding.detail, "2", color)
            )
        })
        .collect();
    say("");
    if !term::interactive() || process::which("fzf").is_none() {
        for row in &rows {
            say(row);
        }
        return status;
    }

    let places = Places::here();
    let chosen = {
        let Ok(scratch) = Scratch::new("ws-health-") else {
            term::fail("no scratch directory for the previews");
            return ExitCode::FAILURE;
        };
        let previews: Vec<String> = findings
            .iter()
            .zip(&repairs)
            .map(|(finding, fix)| {
                let about = match fix {
                    Some(action) => preview::of(action, &catalogue.actions, &catalogue, &places),
                    None => "No catalogue action repairs this row.\n".to_string(),
                };
                format!("{}: {}\n\n{about}", finding.name, finding.detail)
            })
            .collect();
        let command = match picker::write_previews(&scratch.0, &previews) {
            Ok(()) => picker::preview_command(&scratch.0).unwrap_or_default(),
            Err(_) => Vec::new(),
        };
        let how = Fzf {
            prompt: "fix>",
            header: "Pick a finding to run its repair (it asks before changing anything). Esc: done",
            preview: &command,
            preview_window: "down,50%,wrap",
            ..Fzf::default()
        };
        ui::fzf_row(&rows, &how)
        // The previews go here, before a repair is run.
    };
    match chosen {
        Row::Nothing => status,
        Row::Chosen(n) => match repairs[n] {
            Some(fix) => dispatch::run(fix, &catalogue.actions),
            None => {
                say(&format!("{}: {}", findings[n].name, findings[n].detail));
                status
            }
        },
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

fn no_home() -> ExitCode {
    eprintln!("ws: no home directory to run mise in");
    ExitCode::from(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixing(id: &str, rows: &[&str]) -> Action {
        Action {
            id: id.to_string(),
            title: format!("Repair {id}"),
            fixes: rows.iter().map(|row| row.to_string()).collect(),
            ..Action::default()
        }
    }

    #[test]
    fn only_bad_and_warn_rows_with_three_fields_are_findings() {
        let rows = "bad\tpython-env\twpy reports 3.9\nok\tdisk\tfine\nwarn\tfonts\tmissing\textra\nskip\tx\ty\nbad\ttoo few\n\nwarn\t\t\n";
        assert_eq!(
            findings(rows),
            [
                Finding {
                    bad: true,
                    name: "python-env".into(),
                    detail: "wpy reports 3.9".into()
                },
                Finding {
                    bad: false,
                    name: "fonts".into(),
                    detail: "missing".into()
                },
                Finding {
                    bad: false,
                    name: String::new(),
                    detail: String::new()
                },
            ]
        );
        assert_eq!(findings(""), []);
        assert_eq!(
            findings("bad\ta\tb\r\nwarn\tc\td"),
            [
                Finding {
                    bad: true,
                    name: "a".into(),
                    detail: "b".into()
                },
                Finding {
                    bad: false,
                    name: "c".into(),
                    detail: "d".into()
                },
            ]
        );
    }

    #[test]
    fn a_row_is_repaired_by_the_first_action_that_names_it() {
        let actions = [
            fixing("reconcile", &["dotfiles"]),
            fixing("first", &["python-env"]),
            fixing("second", &["python-env", "bootstrap state"]),
        ];
        let finding = |name: &str, detail: &str| Finding {
            bad: true,
            name: name.to_string(),
            detail: detail.to_string(),
        };
        let id = |f: &Finding| repair(f, &actions).map(|action| action.id.as_str());
        assert_eq!(id(&finding("python-env", "x")), Some("first"));
        assert_eq!(id(&finding("bootstrap state", "3 missing")), Some("second"));
        assert_eq!(id(&finding("no such row", "x")), None);
        // Drift that is only dotfiles is reconcile's, whatever row reports it.
        assert_eq!(
            id(&finding("bootstrap state", "dotfiles-only drift")),
            Some("reconcile")
        );
        assert_eq!(
            id(&finding("anything", "run ws reconcile")),
            Some("reconcile")
        );
        // With nothing that fixes dotfiles, the row's own repair stands.
        let without = [fixing("second", &["bootstrap state"])];
        assert_eq!(
            repair(&finding("bootstrap state", "dotfiles-only"), &without).map(|a| a.id.as_str()),
            Some("second")
        );
    }
}

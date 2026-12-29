//! The reconcile picker: fzf over what differs, a preview of each, and an action menu.
//!
//! fzf is given `id<TAB>display` lines and only the id is read back, so nothing the picker
//! shows is ever executed. Each preview is a file in a private scratch directory, shown by
//! `ws _preview <dir> <id>`. Leaving any picker (Esc, Ctrl-C) changes nothing.

use std::io::Write as _;
use std::path::Path;
use std::process::ExitCode;

use serde_json::Value;

use super::diffs::{self, Paint};
use super::model::{self, Class, Item, Load, Model};
use super::reconcile::{self, Scratch, paint};
use super::store::{self, Store};
use crate::core::{process, term};
use crate::ui::{self, Fzf};

const KEYS: [(&str, &str); 4] = [
    ("alt-r", "record"),
    ("alt-a", "apply"),
    ("alt-m", "merge"),
    ("alt-e", "edit"),
];

struct Session<'a> {
    store: Store,
    editor: Option<String>,
    home: &'a Path,
    scratch: Scratch,
    /// The command fzf runs to show a preview: this program's `_preview <dir>`.
    preview: Vec<String>,
}

pub fn run(store: Store, editor: Option<String>, home: &Path) -> ExitCode {
    let scratch = match Scratch::new("ws-reconcile-") {
        Ok(scratch) => scratch,
        Err(error) => {
            eprintln!("ws: no scratch directory for the previews ({error})");
            return ExitCode::FAILURE;
        }
    };
    let me = std::env::current_exe()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "ws".to_string());
    let preview = vec![
        me,
        "_preview".to_string(),
        scratch.0.to_string_lossy().into_owned(),
    ];
    Session {
        store,
        editor,
        home,
        scratch,
        preview,
    }
    .run()
}

fn colored(a: Option<&[u8]>, b: Option<&[u8]>, a_label: &str, b_label: &str) -> Vec<u8> {
    diffs::unified(a, b, a_label, b_label, Paint::Color)
}

fn line(n: usize, item: &Item, home: &Path) -> String {
    let (tag, style) = item.class().tag();
    let place = if item.entry.template() {
        "template".to_string()
    } else if item.in_dir() {
        format!("in {}", item.entry.target)
    } else {
        item.entry.mode.clone()
    };
    format!(
        "{n}\t{} {}  {}",
        term::paint(&format!("{tag:<9}"), style, true),
        model::tilde(&item.live, home),
        term::paint(&place, "2", true)
    )
}

fn edit_config(edit: &Value) -> String {
    edit.get("origin")
        .and_then(|origin| origin.get("config"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn preview_text(item: &Item, home: &Path) -> Vec<u8> {
    let tilde = |path: &Path| model::tilde(path, home);
    let class = item.class();
    let mut head = vec![
        term::paint(&tilde(&item.live), "1", true),
        format!("{}: {}", class.label(), item.why(home)),
    ];
    if item.entry.template() {
        head.push(format!(
            "template: {} (record is off for templates: edit ports changes)",
            tilde(&item.entry.source)
        ));
    } else {
        head.push(format!("source:   {}", tilde(&item.source)));
    }
    if item.in_dir() {
        head.push(format!(
            "entry:    {} (directory; only this file is touched)",
            item.entry.target
        ));
    }
    head.push(format!(
        "baseline: {}",
        if item.has_base {
            "yes"
        } else {
            "none recorded on this host"
        }
    ));
    head.push(String::new());
    let mut out = (head.join("\n") + "\n").into_bytes();
    let live_l = format!("live {}", tilde(&item.live));
    let repo_l = format!(
        "repo {}{}",
        tilde(&item.source),
        if item.entry.template() {
            " (rendered)"
        } else {
            ""
        }
    );
    let (live, want, base) = (
        item.live_data.as_deref(),
        item.intended.as_deref(),
        item.base.as_deref(),
    );
    let mut part = |title: Option<(&str, &str)>, diff: Vec<u8>| {
        if let Some((title, style)) = title {
            out.extend_from_slice(term::paint(title, style, true).as_bytes());
            out.push(b'\n');
        }
        out.extend(diff);
        out.push(b'\n');
    };
    match class {
        Class::Both if item.base.is_some() => {
            part(
                Some(("changed here (last deploy -> live):", "33")),
                colored(base, live, "last deploy", &live_l),
            );
            part(
                Some(("changed in the repo (last deploy -> repo):", "34")),
                colored(base, want, "last deploy", &repo_l),
            );
        }
        Class::Local if item.base.is_some() => {
            part(None, colored(base, live, "last deploy", &live_l))
        }
        Class::Repo | Class::Removed if item.base.is_some() => {
            part(None, colored(base, want, "last deploy", &repo_l))
        }
        _ if item.intended_known => part(
            Some(("live -> repo (what apply would write):", "2")),
            colored(live, want, &live_l, &repo_l),
        ),
        _ => part(None, reconcile::mise_diff(&item.entry.target)),
    }
    out
}

impl Session<'_> {
    fn write_preview(&self, id: &str, text: &[u8]) {
        let _ = crate::core::fs::atomic_write(
            &self.scratch.0.join(format!("{id}.txt")),
            text,
            Some(crate::core::fs::PRIVATE),
        );
    }

    fn refresh(&mut self) -> Model {
        let mut model = model::load(
            &self.store,
            Load {
                status: None,
                home: self.home,
            },
        );
        if model.errors.is_empty() {
            model.render_templates();
            model::record_agreed(&model, &mut self.store, "observe");
        }
        model
    }

    fn run(mut self) -> ExitCode {
        let note = reconcile::recent_snapshot_note(self.store.root());
        loop {
            let model = self.refresh();
            if !model.errors.is_empty() {
                eprintln!("ws: {}", model.errors.join("; "));
                return ExitCode::FAILURE;
            }
            let pending = model.pending();
            if pending.is_empty() && model.edits.is_empty() {
                println!(
                    "{}",
                    paint(
                        &format!(
                            "Nothing to reconcile: all {} managed files match the repo.",
                            model.items.len()
                        ),
                        "32"
                    )
                );
                if !note.is_empty() {
                    println!("{}", paint(&note, "2"));
                }
                return ExitCode::SUCCESS;
            }
            let mut lines = Vec::new();
            for (n, item) in pending.iter().enumerate() {
                self.write_preview(&n.to_string(), &preview_text(item, self.home));
                lines.push(line(n, item, self.home));
            }
            for (n, edit) in model.edits.iter().enumerate() {
                let (path, kind, state) = reconcile::edit_words(edit);
                let config = edit_config(edit);
                let declared = if config.is_empty() {
                    "?".to_string()
                } else {
                    model::tilde(Path::new(&config), self.home)
                };
                let mut text =
                    format!("{path}: {kind} is {state}\ndeclared in {declared}\n\n").into_bytes();
                text.extend(reconcile::mise_diff(&path));
                self.write_preview(&format!("e{n}"), &text);
                lines.push(format!(
                    "e{n}\t{} {path}  {}",
                    term::paint(&format!("{:<9}", "edit"), "36", true),
                    term::paint(&format!("{kind} {state}"), "2", true)
                ));
            }
            // How many of each class, in the order they first appear.
            let mut counts: Vec<(&str, usize)> = Vec::new();
            for item in &pending {
                let label = item.class().label();
                match counts.iter_mut().find(|(seen, _)| *seen == label) {
                    Some((_, n)) => *n += 1,
                    None => counts.push((label, 1)),
                }
            }
            let head = counts
                .iter()
                .map(|(label, n)| format!("{n} {label}"))
                .collect::<Vec<_>>()
                .join(" \u{b7} ");
            let mut header = format!(
                "{head}\nEnter: choose an action   alt-r record  alt-a apply  alt-m merge  alt-e edit   Esc: quit"
            );
            if !note.is_empty() {
                header.push_str(&format!("\n{note}"));
            }
            let expect: Vec<&str> = KEYS.iter().map(|(key, _)| *key).collect();
            let Some(pick) = ui::fzf(
                &lines,
                &Fzf {
                    prompt: "reconcile>",
                    header: &header,
                    preview: &self.preview,
                    preview_window: "right,60%,wrap",
                    expect: &expect,
                    query: "",
                },
            ) else {
                return ExitCode::SUCCESS;
            };
            // Only an id this run wrote is acted on.
            if let Some(n) = pick.id.strip_prefix('e') {
                if let Some(edit) = n.parse::<usize>().ok().and_then(|n| model.edits.get(n)) {
                    self.edit_entry(edit);
                }
                continue;
            }
            let Some(item) = pick.id.parse::<usize>().ok().and_then(|n| pending.get(n)) else {
                continue;
            };
            let action = KEYS
                .iter()
                .find(|(key, _)| *key == pick.key)
                .map(|(_, action)| *action);
            self.act(item, action);
        }
    }

    fn edit_entry(&self, edit: &Value) {
        let (path, kind, _) = reconcile::edit_words(edit);
        let home = self.home.to_string_lossy().into_owned();
        let shown = process::shell_join(&["mise", "-C", &home, "dot", "apply", "--", &path]);
        let choice = ui::choose(
            &format!("{path} ({kind}): [a]pply it, [e]dit its declaration, [s]kip?"),
            &[
                ("a", format!("apply: {shown}")),
                (
                    "e",
                    "edit: open the config file that declares it".to_string(),
                ),
                ("s", "skip".to_string()),
            ],
            "s",
        );
        match choice.as_str() {
            "a" => self.apply_edit(edit, &path),
            "e" => {
                let config = edit_config(edit);
                if !config.is_empty() && !store::refuses("nothing was opened") {
                    ui::edit(&[config.into()], self.editor.as_deref());
                }
            }
            _ => {}
        }
    }

    /// Have mise apply a line or block edit. mise changes an existing file in place there,
    /// so the file as it is goes into a backup set first; if that cannot be saved, mise is
    /// not run. And the edit must still be the one that was shown.
    fn apply_edit(&self, edit: &Value, path: &str) {
        let refuse = |why: &str| {
            eprintln!(
                "{}",
                term::paint(
                    &format!("nothing changed: {why}"),
                    "31",
                    term::color_on_stderr()
                )
            );
        };
        let still_there = || {
            model::status().ok().is_some_and(|doc| {
                doc.get("edits")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .any(|now| {
                        ["path", "edit", "origin"]
                            .iter()
                            .all(|field| now.get(field) == edit.get(field))
                            && now.get("state").and_then(Value::as_str) != Some("applied")
                    })
            })
        };
        if store::refuses("nothing was changed") {
            return;
        }
        if !still_there() {
            refuse(&format!(
                "mise no longer lists that edit for {path} as it was shown. Look at it again."
            ));
            return;
        }
        let file = model::expand(path, self.home);
        let repo = match crate::core::paths::repo() {
            Ok(repo) => repo,
            Err(error) => return refuse(&format!("{error:#}")),
        };
        let mut set =
            super::backup::BackupSet::new(self.store.root(), "reconcile-edit", &repo, self.home);
        let before = crate::core::fs::read_bytes(&file);
        let seen = crate::core::fs::fingerprint(
            &file,
            before.as_ref().ok().and_then(|data| data.as_deref()),
        );
        match &before {
            Ok(None) => {} // nothing there yet: nothing to lose
            Ok(Some(data)) => {
                if let Err(error) = set.save(&file, Some(data), "") {
                    return refuse(&format!(
                        "couldn't back up {path} first ({}), so mise was not run.",
                        model::describe(&error)
                    ));
                }
            }
            Err(error) => {
                return refuse(&format!(
                    "couldn't read {path} to back it up ({}), so mise was not run.",
                    model::describe(error)
                ));
            }
        }
        // Writing the copy took time: the file and the edit are looked at once more before
        // mise is run, as a plan is.
        #[cfg(debug_assertions)]
        if let Some(program) = std::env::var_os("WS_DEBUG_RUN_AFTER_BACKUP") {
            let _ = std::process::Command::new(program).status();
        }
        let now = crate::core::fs::read_bytes(&file);
        let unchanged = now
            .as_ref()
            .is_ok_and(|now| crate::core::fs::fingerprint(&file, now.as_deref()) == seen);
        if !unchanged || !still_there() || store::refuses("nothing was changed") {
            refuse(&format!(
                "{path}, the edit mise lists for it, or the baseline index changed while the backup was \
                 being written, so mise was not run. Look at it again."
            ));
            reconcile::report_backup(&set);
            return;
        }
        let Ok(argv) = process::mise_argv(["dot", "apply", "--yes", "--", path]) else {
            return;
        };
        let mut run = std::process::Command::new(&argv[0]);
        run.args(&argv[1..]);
        for name in crate::core::process::LEGACY_HAND_OFF_ENV {
            run.env_remove(name);
        }
        let _ = std::io::stdout().flush();
        if !run.status().is_ok_and(|status| status.success()) {
            eprintln!(
                "{}",
                term::paint("mise dot apply failed", "31", term::color_on_stderr())
            );
        }
        reconcile::report_backup(&set);
    }

    fn act(&mut self, item: &Item, asked: Option<&'static str>) {
        let home = self.home;
        let live = model::tilde(&item.live, home);
        let actions = reconcile::actions_for(item);
        let mut action = asked;
        if let Some(wanted) = asked
            && !actions.iter().any(|(name, _)| *name == wanted)
        {
            println!(
                "{}",
                paint(
                    &format!(
                        "{wanted} isn't available for {live} ({})",
                        item.class().label()
                    ),
                    "33"
                )
            );
            action = None;
        }
        let action = match action {
            Some(action) => action,
            None => {
                let mut lines = Vec::new();
                // No recommendation without a baseline: ws doesn't know which side changed.
                let sure = !matches!(item.class(), Class::NoBase | Class::Unknown);
                for (n, (name, label)) in actions.iter().enumerate() {
                    let text = match *name {
                        "edit" => b"Opens the editor; nothing is written by ws. After you quit, the file is compared again.".to_vec(),
                        "skip" => b"Leaves the file as it is.".to_vec(),
                        _ => reconcile::plan(item, name, home).render(true),
                    };
                    self.write_preview(&format!("a{n}"), &text);
                    let recommended = if n == 0 && *name != "skip" && sure {
                        term::paint(" (recommended)", "32", true)
                    } else {
                        String::new()
                    };
                    lines.push(format!("a{n}\t{label}{recommended}"));
                }
                let Some(pick) = ui::fzf(
                    &lines,
                    &Fzf {
                        prompt: &format!("{live}>"),
                        header: &format!("{}: {}", item.class().label(), item.why(home)),
                        preview: &self.preview,
                        preview_window: "down,70%,wrap",
                        expect: &[],
                        query: "",
                    },
                ) else {
                    return;
                };
                let chosen = pick
                    .id
                    .strip_prefix('a')
                    .and_then(|n| n.parse::<usize>().ok())
                    .and_then(|n| actions.get(n));
                match chosen {
                    Some((name, _)) => *name,
                    None => return,
                }
            }
        };
        match action {
            "skip" => return,
            "edit" => {
                reconcile::edit_item(item, self.editor.as_deref(), home);
                return;
            }
            _ => {}
        }
        let mut p = reconcile::plan(item, action, home);
        if p.ok && p.conflicts > 0 {
            match reconcile::resolve_conflicts(&p, self.editor.as_deref(), home) {
                Some(resolved) => p = resolved,
                None => {
                    println!("merge aborted: nothing written");
                    return;
                }
            }
        }
        let _ = std::io::stdout().write_all(&p.render(term::color_on_stdout()));
        println!();
        if !p.ok {
            ui::pause();
            return;
        }
        if ui::confirm(&format!("{action} {live}?"), false) {
            reconcile::execute(&mut p, &mut self.store, home, false);
            ui::pause();
        } else {
            println!("nothing changed");
        }
    }
}

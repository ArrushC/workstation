//! `ws bench`: hyperfine's measurements kept with the revision, host and directory they
//! were made in (`records::store`, kind `bench`).
//!
//! What each action prints is the Python's (`scripts/ws/wslib/bench.py`), held to its
//! records, except where the owner decided otherwise (plan, "2.5: the plan", H3, L, N):
//!
//! - **Both hyperfine forms are read.** hyperfine 1.x wrote its statistics at the top of
//!   `results[0]` (`mean`, `stddev`, seconds); hyperfine 2.0, the pinned one, writes them
//!   under `summary.time_wall_clock`, beside their `unit`, which must say `second` before
//!   a number is taken for a time. `results[0]` is kept whole in the record, as hyperfine
//!   wrote it; nothing is migrated and no statistic is made up. A mean that is missing,
//!   not a finite number, or negative is no timing, and is never shown as one; a missing
//!   standard deviation is shown as unavailable.
//! - **A run that leaves no usable result is a failure**: hyperfine exited 0 and its
//!   export is missing, not JSON, or has no usable `results[0]`. The record keeps
//!   hyperfine's exit status and says no usable result was recorded.
//! - **What a record says of its end is believed only whole** (the owner's decision on
//!   #237): `list` shows a time only for a usable result, and for a run that exited 0 with
//!   none it says no usable result was recorded, never a bare `exit=0`; `compare` takes
//!   only records that say they finished with status 0 and hold a usable result, and
//!   refuses one whose result is beside a failed or unfinished end; a percentage that
//!   comes out not finite is not shown as one.
//! - **Counts** are read as Python's `int` reads them and bounded before anything is made.
//! - **Platforms** are compared by `context::same_platform`: the Python's libc suffix is
//!   set aside only between a record it wrote and a native one, and the comparison says so.
//! - Interruption is handled as for `ws runs start` (`supervise::run_inherited`).

use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use super::args::{self, Namespace, Parsed, Value};
use super::context::{self, SamePlatform};
use super::show::{self, NL, die, python_str};
use super::store::{self, Kind, Record};
use super::{signals, supervise};
use crate::core::json::{self, Json};

/// The largest `--runs` or `--warmup` taken.
pub const MOST: u64 = u32::MAX as u64;

/// `ws bench <args>`.
pub fn main(words: &[std::ffi::OsString]) -> ExitCode {
    let namespace = match args::bench(words) {
        Parsed::Namespace(namespace) => namespace,
        Parsed::Exit {
            code,
            stdout,
            stderr,
        } => {
            let _ = io::stdout().write_all(show::lines(&stdout).as_bytes());
            let _ = io::stderr().write_all(show::lines(&stderr).as_bytes());
            return ExitCode::from(code);
        }
    };
    let root = match store::root(Kind::Bench) {
        Ok(root) => root,
        Err(error) => return die(&error.to_string(), 1),
    };
    match namespace.text("action") {
        Some("run") => run(&root, &namespace),
        Some("list") => list(&root, namespace.flag("json")),
        Some("compare") => compare(&root, &namespace),
        _ => die("no such action", 2),
    }
}

/// Which hyperfine wrote a result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// hyperfine 1.x: the statistics at the top of `results[0]`.
    Legacy,
    /// hyperfine 2.0: under `summary.time_wall_clock`.
    Summary,
}

/// The wall-clock statistics of a result, in seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Stats {
    pub form: Form,
    pub mean: f64,
    /// `None`: hyperfine gave none (one run), or it is not a number.
    pub stddev: Option<f64>,
    /// The standard deviation as the record holds it, for showing.
    pub stddev_shown: String,
}

fn number(value: Option<&Json>) -> Option<f64> {
    match value? {
        Json::Number(raw) => raw.parse::<f64>().ok().filter(|n| n.is_finite()),
        _ => None,
    }
}

/// The statistics of `results[0]`, or why there are none that can be used.
pub fn stats(result: &Json) -> Result<Stats, String> {
    if !matches!(result, Json::Object(_)) {
        return Err("the result is not an object".to_string());
    }
    let (form, holder) = match result.get("summary") {
        Some(summary) => {
            let Some(wall) = summary.get("time_wall_clock") else {
                return Err("its summary has no wall-clock time".to_string());
            };
            match wall.get("unit").and_then(Json::as_str) {
                Some("second") => {}
                Some(other) => {
                    return Err(format!("its wall-clock time is in {other:?}, not seconds"));
                }
                None => return Err("its wall-clock time has no unit".to_string()),
            }
            (Form::Summary, wall)
        }
        None => (Form::Legacy, result),
    };
    let mean = number(holder.get("mean"))
        .filter(|mean| *mean >= 0.0)
        .ok_or_else(|| "it has no mean that is a time (a finite number of seconds)".to_string())?;
    let stddev = number(holder.get("stddev")).filter(|value| *value >= 0.0);
    let stddev_shown = match (stddev, holder.get("stddev")) {
        (Some(_), Some(value)) => python_str(value),
        _ => "unavailable".to_string(),
    };
    Ok(Stats {
        form,
        mean,
        stddev,
        stddev_shown,
    })
}

/// A count as given (`--runs`, `--warmup`), bounded: the Python's own words below the
/// least, this program's above the most.
fn count(namespace: &Namespace, dest: &str) -> Option<i128> {
    match namespace.get(dest) {
        // Beyond what an i128 holds: still on the side of zero its sign says.
        Value::Int(n) => n.parse::<i128>().ok().or(Some(if n.starts_with('-') {
            i128::MIN
        } else {
            i128::MAX
        })),
        _ => None,
    }
}

fn run(root: &Path, namespace: &Namespace) -> ExitCode {
    let (Some(runs), Some(warmup)) = (count(namespace, "runs"), count(namespace, "warmup")) else {
        return die("--runs and --warmup must be whole numbers", 2);
    };
    if runs < 2 || warmup < 0 {
        return die("--runs must be >= 2 and --warmup >= 0", 2);
    }
    if runs > i128::from(MOST) || warmup > i128::from(MOST) {
        return die(&format!("--runs and --warmup must be at most {MOST}"), 2);
    }
    let command = namespace.text("command").unwrap_or_default().to_string();
    let label = namespace.text("label").unwrap_or_default().to_string();
    let cwd = match std::env::current_dir() {
        Ok(cwd) => cwd,
        Err(error) => return die(&error.to_string(), 1),
    };
    if let Err(why) = signals::catch() {
        show::warn(&format!(
            "interrupts could not be caught ({why}): an interrupt may leave this benchmark's \
             record unfinished"
        ));
    }
    let place = match context::place(&cwd) {
        Ok(place) => place,
        Err(message) => return die(&format!("{message}; nothing was started"), 1),
    };
    if let Some(signal) = signals::noted() {
        return die("interrupted; nothing was started", signal.status() as u8);
    }
    let made = match store::create(root) {
        Ok(made) => made,
        Err(not_made) => return die(&not_made.said(), 1),
    };
    let mut record = Json::Object(context::with_git(place, &cwd));
    record.set("id", Json::text(&made.id));
    record.set("label", Json::text(label));
    record.set("command", Json::text(command.as_str()));
    record.set("runs", Json::Number(runs.to_string()));
    record.set("warmup", Json::Number(warmup.to_string()));
    record.set("status", Json::text("running"));
    let temp = made
        .dir
        .join(format!(".record.json.ws-tmp-{}", std::process::id()));
    if let Err(error) = store::save(&made.dir, &record) {
        return die(&show::os_error(&error, &temp), 1);
    }
    let export = made.dir.join("hyperfine.json");
    let argv: Vec<String> = [
        "mise",
        "exec",
        "hyperfine",
        "--",
        "hyperfine",
        "--runs",
        &runs.to_string(),
        "--warmup",
        &warmup.to_string(),
        "--export-json",
        &export.to_string_lossy(),
        "--",
        &command,
    ]
    .iter()
    .map(|word| word.to_string())
    .collect();
    let supervised = supervise::run_inherited(&argv, &cwd);
    for said in &supervised.said {
        show::warn(said);
    }
    record.set("status", Json::text("finished"));
    if let Some(error) = &supervised.error {
        record.set("error", Json::text(error.as_str()));
    }
    record.set(
        "exit_code",
        supervised
            .recorded
            .map_or(Json::Null, |code| Json::Number(code.to_string())),
    );
    record.set("ended", Json::text(crate::core::time::now_iso()));
    let mut returned = supervised.returned;
    if supervised.recorded == Some(0) && supervised.error.is_none() {
        match usable_result(&export) {
            Ok(result) => record.set("result", result),
            Err(why) => {
                let said = format!(
                    "hyperfine exited 0 but left no usable result ({why}); none was recorded"
                );
                show::warn(&said);
                record.set("error", Json::text(said));
                returned = 1;
            }
        }
    }
    if let Err(error) = store::save(&made.dir, &record) {
        let _ = die(
            &format!(
                "the benchmark's record could not be finished: {}; it still says it is \
                 running",
                show::os_error(&error, &temp)
            ),
            1,
        );
        returned = if returned != 0 { returned } else { 1 };
    }
    {
        let mut out = io::stdout().lock();
        let _ = write!(out, "ws bench: {}{NL}", made.id);
        let _ = out.flush();
    }
    match u8::try_from(returned) {
        Ok(byte) => ExitCode::from(byte),
        Err(_) => std::process::exit(returned as i32),
    }
}

/// Whether the record's `exit_code` is the whole number 0.
fn exited_zero(record: &Record) -> bool {
    matches!(record.get("exit_code"), Some(Json::Number(raw)) if raw.parse::<i64>() == Ok(0))
}

/// Why a record holding a result does not say it completed successfully, if it does not:
/// it must say `finished`, with the exit status 0, and no error.
fn not_completed(record: &Record) -> Option<String> {
    let status = record
        .get("status")
        .map_or_else(|| "nothing".to_string(), python_str);
    let exit = record
        .get("exit_code")
        .map_or_else(|| "none".to_string(), python_str);
    let failed = record.get("error").is_some_and(show::truthy);
    (record.text("status") != Some("finished") || !exited_zero(record) || failed).then(|| {
        format!(
            "{}: its record holds a result but says status {status}, exit_code {exit}{}, so it \
             is not taken for a completed benchmark; nothing was compared",
            record.id,
            if failed { ", and an error" } else { "" }
        )
    })
}

/// `results[0]` of hyperfine's export, whole, when it holds a usable measurement.
fn usable_result(export: &Path) -> Result<Json, String> {
    let bytes = std::fs::read(export).map_err(|error| show::os_error(&error, export))?;
    let text = String::from_utf8(bytes).map_err(|_| "its export is not UTF-8".to_string())?;
    let value = json::read(&text).map_err(|why| format!("its export: {why}"))?;
    let first = match value.get("results") {
        Some(Json::Array(results)) => results.first().cloned(),
        _ => None,
    }
    .ok_or_else(|| "its export has no results".to_string())?;
    stats(&first)?;
    Ok(first)
}

fn list(root: &Path, as_json: bool) -> ExitCode {
    let items = match store::entries(Kind::Bench, root) {
        Ok(entries) => store::readable(Kind::Bench, entries),
        Err(unlisted) => return die(&unlisted.said(), 1),
    };
    let mut out = io::stdout().lock();
    if as_json {
        let values = Json::Array(items.iter().map(|record| record.value.clone()).collect());
        return match json::write_indented(&values, 2) {
            Ok(text) => {
                let _ = out.write_all(show::lines(&text).as_bytes());
                ExitCode::SUCCESS
            }
            Err(why) => die(&why, 1),
        };
    }
    for record in &items {
        let timing = match record.get("result").map(stats) {
            Some(Ok(stats)) => format!("{:.4}s", stats.mean),
            // hyperfine's 0 is not a measurement: none that can be used was recorded.
            _ if exited_zero(record) => "exit=0 (no usable result)".to_string(),
            _ => format!(
                "exit={}",
                record
                    .get("exit_code")
                    .map_or_else(|| "?".to_string(), python_str)
            ),
        };
        let revision: String = record
            .get("revision")
            .map_or_else(String::new, python_str)
            .chars()
            .take(10)
            .collect();
        let member = |name: &str, missing: &str| {
            record
                .get(name)
                .map_or_else(|| missing.to_string(), python_str)
        };
        let line = format!(
            "{}  {timing}  {revision}  {}  {}  {}{NL}",
            record.id,
            member("host", "?"),
            member("label", ""),
            member("command", "(no command recorded)")
        );
        if out.write_all(line.as_bytes()).is_err() {
            return ExitCode::SUCCESS;
        }
    }
    let _ = out.flush();
    ExitCode::SUCCESS
}

fn compare(root: &Path, namespace: &Namespace) -> ExitCode {
    let entries = match store::entries(Kind::Bench, root) {
        Ok(entries) => entries,
        Err(unlisted) => return die(&unlisted.said(), 1),
    };
    let find = |ident: &str| store::find(Kind::Bench, &entries, ident, store::Purpose::Read);
    let (before, after) = match (
        find(namespace.text("baseline").unwrap_or_default()),
        find(namespace.text("candidate").unwrap_or("latest")),
    ) {
        (Ok(before), Ok(after)) => (before, after),
        (Err(message), _) | (_, Err(message)) => return die(&message, 1),
    };
    let mut differences = Vec::new();
    let mut set_aside = false;
    for name in ["host", "platform", "cwd", "command"] {
        for record in [&before, &after] {
            if record.get(name).is_none() {
                return die(
                    &format!(
                        "{}: the record has no {name}, so it cannot be compared; nothing was \
                         compared",
                        record.id
                    ),
                    2,
                );
            }
        }
        let (a, b) = (before.get(name).unwrap(), after.get(name).unwrap());
        if a == b {
            continue;
        }
        if name == "platform"
            && let (Some(a), Some(b)) = (a.as_str(), b.as_str())
            && context::same_platform(a, b) == Some(SamePlatform::BesideTheLibcSuffix)
        {
            set_aside = true;
            continue;
        }
        differences.push(name);
    }
    if !differences.is_empty() && !namespace.flag("allow_mismatch") {
        return die(
            &format!(
                "comparison differs in {}; use --allow-mismatch to compare explicitly",
                differences.join(", ")
            ),
            2,
        );
    }
    let (Some(old_result), Some(new_result)) = (before.get("result"), after.get("result")) else {
        return die("both benchmarks must have completed successfully", 2);
    };
    if let Some(why) = not_completed(&before).or_else(|| not_completed(&after)) {
        return die(&why, 2);
    }
    let (old, new) = match (stats(old_result), stats(new_result)) {
        (Ok(old), Ok(new)) => (old, new),
        (Err(why), _) => {
            return die(
                &format!("{}: its result is not usable: {why}", before.id),
                2,
            );
        }
        (_, Err(why)) => return die(&format!("{}: its result is not usable: {why}", after.id), 2),
    };
    let mut text = format!(
        "{}: {:.6}s\n{}: {:.6}s\n",
        before.id, old.mean, after.id, new.mean
    );
    if old.mean > 0.0 {
        let change = (new.mean / old.mean - 1.0) * 100.0;
        if change.is_finite() {
            text.push_str(&format!(
                "Mean elapsed time: {change:+.2}% (negative is faster)\n"
            ));
        } else {
            text.push_str(
                "Mean elapsed time: the change cannot be given as a percentage (the baseline's \
                 mean is too small for it)\n",
            );
        }
    }
    if old.form != new.form {
        text.push_str(
            "The two were measured by different versions of hyperfine (1.x and 2.0): their \
             methods may differ.\n",
        );
    }
    if set_aside {
        text.push_str(
            "The platforms were compared without the Python's C library suffix (it describes \
             the interpreter that wrote the older record, not this host): the environments \
             are not shown to be the same.\n",
        );
    }
    text.push_str(
        "Compare the recorded spread as well as the mean; this is not a significance test.\n",
    );
    for (record, stats) in [(&before, &old), (&after, &new)] {
        let member = |name: &str| {
            record
                .get(name)
                .map_or_else(|| "(not recorded)".to_string(), python_str)
        };
        text.push_str(&format!(
            "  {}: stddev={}  revision={}  dirty={}\n",
            record.id,
            stats.stddev_shown,
            member("revision"),
            member("dirty")
        ));
    }
    let _ = io::stdout().write_all(show::lines(&text).as_bytes());
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Json {
        json::read(text).unwrap()
    }

    #[test]
    fn both_forms_are_read_and_nothing_unusable_is_a_time() {
        let legacy = stats(&read("{\"mean\": 0.5, \"stddev\": 0.1}")).unwrap();
        assert_eq!(
            (legacy.form, legacy.mean, legacy.stddev),
            (Form::Legacy, 0.5, Some(0.1))
        );
        let new = stats(&read(
            "{\"summary\": {\"time_wall_clock\": {\"unit\": \"second\", \"mean\": 0.25, \"stddev\": 0.01}}}",
        ))
        .unwrap();
        assert_eq!((new.form, new.mean), (Form::Summary, 0.25));
        let alone = stats(&read("{\"mean\": 2, \"stddev\": null}")).unwrap();
        assert_eq!(
            (alone.mean, alone.stddev_shown.as_str()),
            (2.0, "unavailable")
        );
        for unusable in [
            "{}",
            "{\"mean\": null}",
            "{\"mean\": \"fast\"}",
            "{\"mean\": -1.0}",
            "{\"summary\": {}}",
            "{\"summary\": {\"time_wall_clock\": {\"mean\": 0.25}}}",
            "{\"summary\": {\"time_wall_clock\": {\"unit\": \"millisecond\", \"mean\": 0.25}}}",
            "\"none\"",
            "[]",
        ] {
            assert!(stats(&read(unusable)).is_err(), "{unusable}");
        }
    }
}

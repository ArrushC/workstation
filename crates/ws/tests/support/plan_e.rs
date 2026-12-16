//! Plan E's counts of the accepted corpus, which stage 2.6b's decisions change (phase 2 plan,
//! "2.6: the plan", E, M2 and Q.1, Q.9), in one place: `identity_reference.rs` derives them
//! again from every accepted transcript and pins them
//! (`the_accepted_corpus_is_as_plan_e_counts_it`); `records_reference.rs` holds the binary to
//! those transcripts with exactly these expectations changed.
#![allow(dead_code)]

/// Plan E's eighteen cases (36 transcripts): a record from before whose pid is the test's
/// live process, computed `running`. Decided (Q.1E): their records' `started` predate the
/// test's process, so the word becomes `unknown`, and only the word.
pub const PLAN_E_RUNNING: &[&str] = &[
    "list",
    "list-damaged",
    "list-query-as-json-escapes-it",
    "list-query-empty",
    "no-action",
    "picker-an-answer-never-offered",
    "picker-another-key",
    "picker-cancel",
    "picker-enter",
    "picker-latest-never-offered",
    "picker-list-at-a-terminal",
    "picker-no-key-line",
    "picker-nothing-matches",
    "picker-rerun",
    "picker-terminal-without-fzf",
    "picker-two-rows",
    "resume-reads-the-runs",
    "show-running",
];

/// The one of the eighteen that `resume` shows (its `running` list): `resume`'s to adjust,
/// with `resume`.
pub const RESUME_OWNS: &str = "resume-reads-the-runs";

/// The accepted cases that show `ws resume --json` rows (plan E's `resume-reads-the-runs`, and
/// `held-running-then-finished`, which reads its own record while it is held and after):
/// natively each row gains the approved `unverified` key (L4, Q.1E).
pub const RESUME_ROWS: &[&str] = &["resume-reads-the-runs", "held-running-then-finished"];

/// The fourteen accepted `pid-*` cases: a record whose `pid` is no pid. Decided (Q.1A): it
/// does not show that the supervisor ended: `unknown`, not `interrupted`.
pub const PID_CASES: &[&str] = &[
    "pid-a-fraction",
    "pid-a-list",
    "pid-a-number-as-text",
    "pid-absent",
    "pid-beyond-32-bits",
    "pid-beyond-any-pid",
    "pid-minus-one",
    "pid-negative",
    "pid-null",
    "pid-of-a-live-process-as-a-fraction",
    "pid-of-a-live-process-as-text",
    "pid-text",
    "pid-true",
    "pid-zero",
];

/// Whether a transcript shows a run record written during its case (one of plan E's 93):
/// a part `--- written: state/runs/<id N>/record.json`.
pub fn writes_a_run_record(text: &str) -> bool {
    text.lines().any(|line| {
        line.strip_prefix("--- written: state/runs/<id ")
            .and_then(|rest| rest.split_once('>'))
            .is_some_and(|(n, rest)| {
                n.bytes().all(|b| b.is_ascii_digit())
                    && (rest == "/record.json" || rest.starts_with("/record.json ("))
            })
    })
}

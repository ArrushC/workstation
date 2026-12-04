# ws Phase 0: Distribution Spike Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Prove that GitHub Actions can build and attest a placeholder executable, GitHub Releases can publish it immutably, and mise can install it under `locked = true` on every supported platform, before any real port starts.

**Architecture:** A Cargo workspace with a placeholder program (`crates/ws`, binary name `ws-spike`) and a maintenance tool (`crates/wsdev`) that holds the release rules. A release workflow builds, attests and publishes on a version bump, then opens a draft pin PR through a GitHub App. Install checks run that pin PR's tree in clean containers and on a Windows runner. Nothing is merged that changes a real workstation.

**Tech Stack:** Rust 1.100.1 (edition 2024), `clap` for `wsdev` only, GitHub Actions (`actions/attest-build-provenance`, `actions/create-github-app-token`, `peter-evans/create-pull-request`), mise 2026.12.0 GitHub backend.

**Spec:** `docs/superpowers/specs/2026-12-04-ws-rust-design.md` (sections 5.1, 6, 10, 14 Phase 0, Appendix A)

## Global Constraints

- The placeholder's binary is `ws-spike` (`ws-spike.exe`). No file named `ws` or `ws.exe` is built, packaged or installed in this phase. The Python `ws` and every shell wrapper stay untouched.
- The pin PR (`automation/ws-pin`) is opened as a **draft** and is **not merged** in Phase 0. `config.toml`, the lock files and the TOOLS block on `main` do not change.
- No `[settings]` change in `config.toml`. No change to `bootstrap.sh`, `bootstrap.ps1`, `tasks/`, `dotfiles/`, `scripts/ws/`.
- Tool key: `github:ArrushC/workstation`. Tag prefix: `ws-v`. Assets: `ws-<version>-x86_64-unknown-linux-musl.tar.gz`, `ws-<version>-x86_64-pc-windows-msvc.zip`.
- Linux binary fully static (musl). Windows binary links the C runtime statically.
- Release build version string: `ws-spike <version> (<12-hex commit>)`. Any other build: `ws-spike <version>-dev (<commit or unknown>)`.
- Workflow permissions default to `contents: read`; each job adds only what it needs.
- Agents never apply to the real `$HOME`, never run sudo, never touch repository settings or secrets. Owner actions are marked **OWNER**.
- New shell: LF, mode 100755, `shfmt -i 2` clean, ShellCheck clean. New `.ps1`: listed in `scripts/check-ps.ps1` `$targets`, parseable by Windows PowerShell 5.1.
- Every claim in the evidence file is labelled `verified`, `from documentation` or `not testable here`.
- Land through PRs; the owner merges. Push every commit.

## Review Focus

1. **A file named `ws` reaches a `PATH`.** Expected: impossible in Phase 0. Pinned by Task 1's `binary_is_not_named_ws` test and Task 5's archive-listing assertion.
2. **A draft release left by a failed run.** Expected: treated as unpublished; the next run rebuilds and publishes. Pinned by Task 2's `draft_is_not_published` test and Task 6 step 4.
3. **CI checkout without tags.** Expected: `version-check` says which tag it compared against, or `no ws-v* tags found`, so a missing fetch shows in the log instead of passing silently. Pinned by Task 2's `reports_basis` test.
4. **Latest release not above the pin.** Expected: the pin script changes nothing and exits 0, including when a run finishes out of order. Pinned by Task 4's `test-ws-pin.sh` cases 3 and 4.
5. **A malformed version** (`1.2`, `01.2.3`, `1.2.3-rc1`, empty). Expected: a parse error naming the string, never a mis-ordered comparison. Pinned by Task 2's `rejects_malformed` test.

---

### Task 1: Workspace and placeholder program

**Files:**
- Create: `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `.cargo/config.toml`
- Create: `crates/ws/Cargo.toml`, `crates/ws/build.rs`, `crates/ws/src/main.rs`, `crates/ws/tests/cli.rs`
- Modify: `.gitignore` (append `/target/` only; leave the uncommitted `/graft/` lines and `.ignore` alone, stage with `git add -p`)
- Modify: `scripts/ci-scope.sh` (one rule), `scripts/test-ci-scope.sh` (cases)

**Interfaces:**
- Produces: package `ws` version `0.0.1`, `[[bin]] name = "ws-spike"`; commands `ws-spike --version` and `ws-spike check-repo <dir>`; build-time env `WS_RELEASE` (`1` = release build) and `WS_BUILD_COMMIT`.

- [ ] **Step 1: Get a toolchain without touching the real home.** Run, from the scratchpad directory `S`:
  `MISE_LOCKED=0 MISE_RUSTUP_HOME=$S/rustup MISE_CARGO_HOME=$S/cargo MISE_DATA_DIR=$S/mise-data mise -C /tmp install rust@1.100.1`, then put `$S/cargo/bin` first on `PATH` with `RUSTUP_HOME`/`CARGO_HOME` exported for the session. Expected: `cargo --version` prints 1.100.1. Record the exact command and result in the evidence notes (it is early input to criterion 10). If it fails, record the error and use CI as the only build loop.
- [ ] **Step 2: Write the failing tests** in `crates/ws/tests/cli.rs`:

```rust
const BIN: &str = env!("CARGO_BIN_EXE_ws-spike");

#[test]
fn binary_is_not_named_ws() {
    let stem = std::path::Path::new(BIN).file_stem().unwrap();
    assert_eq!(stem, "ws-spike");
}

#[test]
fn version_line_shape() {
    let out = std::process::Command::new(BIN).arg("--version").output().unwrap();
    assert!(out.status.success());
    let line = String::from_utf8(out.stdout).unwrap();
    // local build: never claims to be a release
    assert!(line.starts_with(concat!("ws-spike ", env!("CARGO_PKG_VERSION"), "-dev (")), "{line}");
    assert!(line.trim_end().ends_with(')'));
}

#[test]
fn check_repo_is_a_labelled_placeholder() {
    let out = std::process::Command::new(BIN).args(["check-repo", "."]).output().unwrap();
    assert!(out.status.success());
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(err.contains("placeholder: no compatibility guarantee"), "{err}");
}

#[test]
fn unknown_command_exits_2() {
    let out = std::process::Command::new(BIN).arg("help").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
}
```

- [ ] **Step 3: Run** `cargo test -p ws`. Expected: does not compile (no crate yet).
- [ ] **Step 4: Create the workspace.**
  - `Cargo.toml`: `[workspace] members = ["crates/ws", "crates/wsdev"]`, `resolver = "3"`; `[workspace.package] edition = "2024"`; `[profile.release] opt-level = 3, lto = "thin", codegen-units = 1, strip = "symbols", panic = "abort"` (starting values; Task 6 records size and start time, nothing is tuned in this phase).
  - `rust-toolchain.toml`: `channel = "1.100.1"`, `profile = "minimal"`, `components = ["clippy", "rustfmt"]`, `targets = ["x86_64-unknown-linux-musl"]`.
  - `.cargo/config.toml`: `[target.x86_64-pc-windows-msvc] rustflags = ["-C", "target-feature=+crt-static"]`.
  - `crates/ws/Cargo.toml`: name `ws`, version `0.0.1`, `publish = false`, no dependencies.
  - `crates/ws/build.rs`: emits `WS_VERSION_SUFFIX` (empty when env `WS_RELEASE=1`, else `-dev`) and `WS_COMMIT` (env `WS_BUILD_COMMIT`, else `git rev-parse --short=12 HEAD`, else `unknown`); `rerun-if-env-changed` for both.
  - `crates/ws/src/main.rs`: hand-parsed arguments. `--version` prints the line and exits 0; `check-repo <dir>` prints `placeholder: no compatibility guarantee until phase 1` to stderr and exits 0; anything else prints a one-line usage to stderr and exits 2.
  - Task 2 creates `crates/wsdev`; until then list only `crates/ws` in `members`.
- [ ] **Step 5: Run** `cargo test -p ws && cargo fmt --check && cargo clippy --all-targets -- -D warnings`. Expected: 4 passed, no warnings.
- [ ] **Step 6: Scope rule.** In `scripts/ci-scope.sh`, beside the `docs/* | .claude/* ...` arm, add an arm matching `Cargo.toml | Cargo.lock | rust-toolchain.toml | .cargo/* | crates/*` with no `need` (the Rust workflow, Task 3, covers them). In `scripts/test-ci-scope.sh` add `expect "" "crates/ws/src/main.rs"` and `expect "" "Cargo.lock"` in the file's existing style, and add `crates` to the directory-collapsing `sed` so the "every tracked file has a rule" case sees one path per tree.
- [ ] **Step 7: Run** `bash scripts/test-ci-scope.sh` (expect `all N ci-scope cases passed`) and `mise run lint` (expect `all invariant checks passed`).
- [ ] **Step 8: Commit** `Cargo.toml Cargo.lock rust-toolchain.toml .cargo crates/ws scripts/ci-scope.sh scripts/test-ci-scope.sh` and the one `.gitignore` hunk: `ws spike: workspace and placeholder program`.

### Task 2: Release rules in wsdev

**Files:**
- Create: `crates/wsdev/Cargo.toml`, `crates/wsdev/src/main.rs`, `crates/wsdev/src/release.rs`
- Modify: `Cargo.toml` (add the member)

**Interfaces:**
- Produces, in `release.rs`:
  - `pub const RELEASE_INPUTS: &[&str] = &["crates/ws", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".cargo/config.toml", ".github/workflows/ws-release.yml"];`
  - `pub struct Version { major: u64, minor: u64, patch: u64 }` with `Ord`, `Display`, `FromStr` (exactly three dot-separated decimal fields, no leading zeros, nothing else).
  - `pub fn highest(tags: &[String]) -> Result<Option<Version>>` (takes names like `ws-v0.0.1`; ignores names without the prefix; errors on a prefixed name that does not parse).
  - `pub enum Check { Ok { basis: String }, NeedsBump { highest: Version } }` and `pub fn version_check(declared: &Version, highest: Option<&Version>, inputs_differ: impl FnOnce(&Version) -> Result<bool>) -> Result<Check>`.
  - `pub enum State { Publish, Duplicate, Conflict }` and `pub fn release_state(declared: &Version, published: &[Version], inputs_differ: impl FnOnce(&Version) -> Result<bool>) -> Result<State>`.
- Produces, CLI: `wsdev release-inputs` (one path per line); `wsdev version-check` (exit 0 or 1; first stdout line is `compared against ws-v<x>` or `no ws-v* tags found`); `wsdev release-state` (prints `publish`, `duplicate` or `conflict`; exit 0 for the first two, 1 for `conflict`). Declared version comes from `crates/ws/Cargo.toml`; tags from `git tag -l 'ws-v*'`; `inputs_differ(v)` is `git diff --quiet ws-v<v> HEAD -- <RELEASE_INPUTS>`.

- [ ] **Step 1: Write the failing unit tests** in `release.rs` (`#[cfg(test)]`):

```rust
#[test] fn orders_numerically() { assert!(v("0.10.0") > v("0.9.9")); assert!(v("1.0.0") > v("0.99.99")); }
#[test] fn rejects_malformed() { for s in ["1.2", "01.2.3", "1.2.3-rc1", "", "1.2.3.4", "v1.2.3"] { assert!(s.parse::<Version>().is_err(), "{s}"); } }
#[test] fn highest_ignores_foreign_tags() { assert_eq!(highest(&tags(&["v9.9.9", "ws-v0.0.2", "ws-v0.0.10"])).unwrap(), Some(v("0.0.10"))); }
#[test] fn highest_errors_on_bad_ws_tag() { assert!(highest(&tags(&["ws-vx"])).is_err()); }
#[test] fn no_tags_is_ok() { assert!(matches!(version_check(&v("0.0.1"), None, |_| unreachable!()).unwrap(), Check::Ok { .. })); }
#[test] fn reports_basis() { let Check::Ok { basis } = version_check(&v("0.0.1"), None, |_| unreachable!()).unwrap() else { panic!() }; assert_eq!(basis, "no ws-v* tags found"); }
#[test] fn unchanged_inputs_need_no_bump() { assert!(matches!(version_check(&v("0.0.1"), Some(&v("0.0.1")), |_| Ok(false)).unwrap(), Check::Ok { .. })); }
#[test] fn changed_inputs_need_a_higher_version() {
    assert!(matches!(version_check(&v("0.0.1"), Some(&v("0.0.1")), |_| Ok(true)).unwrap(), Check::NeedsBump { .. }));
    assert!(matches!(version_check(&v("0.0.2"), Some(&v("0.0.1")), |_| Ok(true)).unwrap(), Check::Ok { .. }));
}
#[test] fn lower_than_highest_with_changes_needs_bump() { assert!(matches!(version_check(&v("0.0.1"), Some(&v("0.0.2")), |_| Ok(true)).unwrap(), Check::NeedsBump { .. })); }
#[test] fn unpublished_version_publishes() { assert!(matches!(release_state(&v("0.0.2"), &[v("0.0.1")], |_| unreachable!()).unwrap(), State::Publish)); }
#[test] fn draft_is_not_published() { /* a draft has no tag, so it is absent from `published` */ assert!(matches!(release_state(&v("0.0.2"), &[], |_| unreachable!()).unwrap(), State::Publish)); }
#[test] fn same_inputs_is_duplicate() { assert!(matches!(release_state(&v("0.0.1"), &[v("0.0.1")], |_| Ok(false)).unwrap(), State::Duplicate)); }
#[test] fn different_inputs_is_conflict() { assert!(matches!(release_state(&v("0.0.1"), &[v("0.0.1")], |_| Ok(true)).unwrap(), State::Conflict)); }
```

- [ ] **Step 2: Run** `cargo test -p wsdev`. Expected: does not compile.
- [ ] **Step 3: Implement** the items in Interfaces. `wsdev` depends on `clap` (derive) and `anyhow`; it reads `crates/ws/Cargo.toml` with the `toml` crate. Git is called as a child process with an argument vector.
- [ ] **Step 4: Run** `cargo test -p wsdev`. Expected: 13 passed. Then `cargo run -q -p wsdev -- version-check`: expected first line `no ws-v* tags found`, exit 0; `cargo run -q -p wsdev -- release-state`: expected `publish`.
- [ ] **Step 5: Commit** `ws spike: release rules (version check, release state)`.

### Task 3: Rust CI workflow

**Files:**
- Create: `.github/workflows/ws-ci.yml`
- Create: `crates/wsdev/tests/workflows.rs`

**Interfaces:**
- Consumes: `wsdev release-inputs`, `wsdev version-check`.
- Produces: workflow `ws-ci`, jobs `rust` (matrix `ubuntu-latest`, `windows-latest`) and `version-rule` (ubuntu). Task 5 adds a third job.

- [ ] **Step 1: Write the failing test** `release_workflow_paths_match_inputs` in `crates/wsdev/tests/workflows.rs`: parse `.github/workflows/ws-release.yml` with `serde_yaml_ng` (dev-dependency) and assert the set under `on.push.paths` equals `RELEASE_INPUTS` with `crates/ws` written as `crates/ws/**`. Mark it `#[ignore = "ws-release.yml arrives in task 4"]` in this task; Task 4 removes the attribute.
- [ ] **Step 2: Write `ws-ci.yml`.** Triggers: `pull_request` and `push` to `main`, both with `paths`: `crates/**`, `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `.cargo/**`, `.github/workflows/ws-*.yml`, `config.toml`, `mise.lock`, `scripts/ws-*`. Concurrency as `lint.yml` does it. `permissions: contents: read`.
  - `rust`: checkout; `rustup show` (installs the pinned toolchain from `rust-toolchain.toml`); `Swatinem/rust-cache@v2`; `cargo fmt --all --check`; `cargo clippy --workspace --all-targets --locked -- -D warnings`; `cargo test --workspace --locked`.
  - `version-rule`: checkout with `fetch-depth: 0` and tags; `cargo run -q -p wsdev --locked -- version-check`.
- [ ] **Step 3: Verify.** Push the branch and open the PR (Task 5 finishes it). Expected: `rust` green on both OSes, `version-rule` log starts with `no ws-v* tags found`. `mise run lint` locally stays green (the new file matches the existing `.github/workflows/*` scope rule).
- [ ] **Step 4: Commit** `ws spike: Rust CI`.

### Task 4: Release workflow and pin script

**Files:**
- Create: `.github/workflows/ws-release.yml`
- Create: `scripts/ws-pin.sh`, `scripts/test-ws-pin.sh`
- Modify: `scripts/check-invariants.sh` (`check_self_tests`: add `scripts/test-ws-pin.sh` to both the header string and the loop list)
- Modify: `crates/wsdev/tests/workflows.rs` (remove `#[ignore]`)

**Interfaces:**
- Consumes: `wsdev release-state`; repository variable `WS_APP_ID`, secret `WS_APP_PRIVATE_KEY` (Appendix A of the spec); optional repository variable `WS_RELEASE_INJECT_FAILURE`.
- Produces: `scripts/ws-pin.sh [--dry-run]`. Reads `GH_TOKEN`. Finds the highest non-draft, non-prerelease `ws-v*` release with `gh release list --json tagName,isDraft,isPrerelease`. Compares with the version in `config.toml`'s `"github:ArrushC/workstation"` line (absent counts as lower than anything). When higher: writes this exact line, replacing the existing one or, when absent, inserting it directly after the `[tools]` header:

  ```toml
  "github:ArrushC/workstation" = { version = "<v>", version_prefix = "ws-v", platforms = { linux-x64 = { asset_pattern = "ws-{{version}}-x86_64-unknown-linux-musl.tar.gz" }, windows-x64 = { asset_pattern = "ws-{{version}}-x86_64-pc-windows-msvc.zip" } } }
  ```

  then locks both platforms with the recipe in `docs/claude/verification.md` (throwaway `XDG_CONFIG_HOME` symlink, run from `/tmp`, `MISE_LOCKED=0`, `MISE_ENV=linux --platform linux-x64` and `MISE_ENV=windows --platform windows-x64`, naming only this tool), fails unless `mise.lock` then records a checksum for both platforms and `github-attestations` provenance for the tool, and runs `scripts/gen-tool-memory.sh`. Prints `changed=true|false` and `version=<v>`, also appended to `$GITHUB_OUTPUT` when set. Exit 0 when nothing to do; 1 on any failure, leaving the tree as it found it.

- [ ] **Step 1: Write `scripts/test-ws-pin.sh`** in the style of `scripts/test-bump-lock-retry.sh`: a temp copy of `config.toml` and `mise.lock`, stand-in `gh` and `mise` on `PATH` (the `mise` stand-in appends lock entries with or without the provenance line as the case asks), `scripts/gen-tool-memory.sh` replaced by a no-op through an env hook. Cases, each asserting exit code, the printed `changed=`/`version=` and the resulting pin line:
  1. No entry, release `ws-v0.0.1` published: entry inserted after `[tools]`, `changed=true`.
  2. Entry at 0.0.1, releases 0.0.1 and 0.0.2: line replaced, exactly one such line remains.
  3. Entry at 0.0.2, highest release 0.0.2: `changed=false`, files byte-identical.
  4. Entry at 0.0.3, highest release 0.0.2 (out-of-order run): `changed=false`, files byte-identical.
  5. Highest release is a draft, next is published: the published one is used.
  6. Lock stand-in fails: exit 1, files byte-identical.
  7. Lock written without provenance: exit 1, message names the tool, files byte-identical.
  8. `--dry-run` with a newer release: prints `changed=true`, files byte-identical.
  Last line on success: `all 8 ws-pin cases passed`.
- [ ] **Step 2: Run** `bash scripts/test-ws-pin.sh`. Expected: fails (no script).
- [ ] **Step 3: Implement `scripts/ws-pin.sh`** to the interface. `git update-index --chmod=+x` both scripts.
- [ ] **Step 4: Run** `bash scripts/test-ws-pin.sh` (expect the last line above), add it to `check_self_tests`, then `mise run lint` (expect green, including shfmt and ShellCheck).
- [ ] **Step 5: Write `ws-release.yml`.** Triggers: `push` to `main` with `paths` equal to `RELEASE_INPUTS` (`crates/ws/**` for the directory); `schedule` daily at `23 5 * * *`; `workflow_dispatch`. `concurrency: { group: ws-release, cancel-in-progress: false }`. Every job starts with a guard: `github.ref == 'refs/heads/main'`. Jobs:
  - `plan` (ubuntu, `fetch-depth: 0` with tags): runs `wsdev release-state`; outputs `state` and `version`; `conflict` fails the run with "two changes claimed version <v>: bump the version".
  - `test` (matrix ubuntu, windows; `if state == publish`): fmt, clippy, tests, as `ws-ci`.
  - `build` (needs `test`; matrix): ubuntu builds `--release --locked --target x86_64-unknown-linux-musl`, windows builds `--release --locked --target x86_64-pc-windows-msvc`, both with `WS_RELEASE=1` and `WS_BUILD_COMMIT=${GITHUB_SHA::12}`. Packages `ws-spike` into the `.tar.gz` and `ws-spike.exe` into the `.zip` (archive root, no directory). Asserts the archive lists exactly that one file. Uploads as a workflow artifact.
  - `smoke` (needs `build`): Linux binary run inside `almalinux:8` and `almalinux:9` (`docker run --rm -v`), asserting the exact version line and that `file` reports `statically linked`; Windows binary run on `windows-latest` from `powershell.exe` (5.1), asserting the same line.
  - `publish` (needs `smoke`; `permissions: contents: write, id-token: write, attestations: write`): `actions/attest-build-provenance@v2` over both archives; delete a draft release for the tag if one exists; `gh release create ws-v<v> --draft --target $GITHUB_SHA` with both archives; if `vars.WS_RELEASE_INJECT_FAILURE == 'draft'`, fail here; `gh release edit ws-v<v> --draft=false`.
  - `pin` (needs `plan`, `publish`; `if: always() && plan succeeded && (publish succeeded || state == duplicate)`; also the path the daily run takes): `actions/create-github-app-token@v2` with `vars.WS_APP_ID` and `secrets.WS_APP_PRIVATE_KEY`; checkout `main` with that token; `jdx/mise-action@v4` (`version: 2026.12.0`, `install: false`); `scripts/ws-pin.sh`; when `changed=true`, `peter-evans/create-pull-request@v7` with the App token, `branch: automation/ws-pin`, `draft: true`, title `chore(ws): pin ws-v<v>`, body stating "Phase 0: evidence only, do not merge".
- [ ] **Step 6: Run** `cargo test -p wsdev` with the `#[ignore]` removed. Expected: `release_workflow_paths_match_inputs` passes.
- [ ] **Step 7: Commit** `ws spike: release workflow and pin script`.

### Task 5: Install checks

**Files:**
- Create: `scripts/ws-install-check.sh`, `scripts/ws-install-check.ps1`
- Modify: `scripts/check-ps.ps1` (`$targets`: add `'scripts/ws-install-check.ps1'`)
- Modify: `.github/workflows/ws-ci.yml` (job `pinned-binary`)

**Interfaces:**
- Consumes: a tree whose `config.toml` carries the tool line and whose `mise.lock` has its entries (the pin PR's tree); `bootstrap.sh`'s `install_mise` through `WORKSTATION_BOOTSTRAP_LIB=1`.
- Produces: `scripts/ws-install-check.sh <case>...` and `scripts/ws-install-check.ps1 -Case <name[]>`; each case prints `ok <case>: <detail>` or `FAIL <case>: <detail>`; exit 1 if any failed. Both refuse to run unless `WS_INSTALL_CHECK_DISPOSABLE=1` is set (they write under the home directory of a container or runner).

Cases (same names in both scripts; `prune` and `scratch-config` are Linux only):

| Case | What it does | Passes when |
|---|---|---|
| `cold` | Copies the tree to `~/.config/mise`; Linux: `install_mise` from `bootstrap.sh`, Windows: mise is already provided by the runner step; asserts no `miserc.toml`; `mise -C ~ install github:ArrushC/workstation` | exit 0; `installs/` holds exactly one tool directory; the binary prints the pinned version line; no file named `ws` or `ws.exe` exists under `installs/` |
| `no-runtimes` | (Linux) asserts `python3`, `cargo`, `node`, `pwsh` are absent before `cold` | all absent |
| `tamper` | Copies the tree, flips one hex digit of the tool's current-platform checksum in the copy's `mise.lock`, installs from the copy into a fresh data dir | install exits non-zero and nothing is left under `installs/` |
| `scratch-config` | Uninstalls; exports the tree to a scratch directory; installs with `XDG_CONFIG_HOME` pointing at it, from `/tmp` | the version appears under the normal `~/.local/share/mise/installs` |
| `prune` | Needs two published versions. Installs the older one with `MISE_LOCKED=0 mise install <tool>@<older>`; runs `mise prune --dry-run` with and without `MISE_PRUNE_EXCLUDE=github:ArrushC/workstation`; then `mise uninstall <tool>@<older>` | listed as prunable without the exclusion, not listed with it, gone after uninstall, pinned version still runs |

- [ ] **Step 1: Write both scripts** to the table. The `.ps1` uses no syntax newer than PowerShell 5.1.
- [ ] **Step 2: Add the job** `pinned-binary` to `ws-ci.yml`: runs only when `config.toml` contains the tool key (`grep -q`), so it is a no-op on `main` in Phase 0 and live on the pin PR. Linux legs: `almalinux:8` and `almalinux:9` containers with only `curl git tar gzip` installed, cases `no-runtimes cold tamper scratch-config prune` (`prune` skipped with a printed reason when fewer than two releases exist). Windows leg: `jdx/mise-action@v4` (`install: false`), then the script under `powershell.exe` with cases `cold tamper`.
- [ ] **Step 3: Verify locally what can be.** `shellcheck scripts/ws-install-check.sh`, `mise run fmt`, `mise run lint` (green), `mise run ps-lint` if `pwsh` is present. Running the cases needs a published release: that is Task 6.
- [ ] **Step 4: Commit** `ws spike: install checks`, push. The PR now holds Tasks 1 to 5. Hand it to the owner.

### Task 6: Run the lifecycle and collect evidence

**Files:**
- Create: `docs/superpowers/specs/2026-12-04-ws-phase0-evidence.md` (one section per criterion: label, where it ran, the command, the output or run URL)

**Interfaces:**
- Consumes: everything above; **OWNER** has completed Appendix A1 to A3 and merges PRs.

- [ ] **Step 1 (OWNER): merge the Task 1-5 PR.** Expected: `ws-release` starts on the push.
- [ ] **Step 2: Criterion 1.** Watch the run (`gh run watch`). Expected: release `ws-v0.0.1`, not draft, two assets, `gh release view ws-v0.0.1 --json isImmutable,assets`; `gh attestation verify <asset> --repo ArrushC/workstation` succeeds for both. Record size of each binary and `hyperfine -N 'ws-spike --version'` start time.
- [ ] **Step 3: Criteria 3, 4.** Expected: draft PR `chore(ws): pin ws-v0.0.1` authored by the App; its `lint`, `ws-ci` and `disk-budget` runs start without approval; its `mise.lock` diff shows a checksum per platform and `github-attestations`. If the lock step failed for provenance, stop: this is a return-to-design condition.
- [ ] **Step 4: Criterion 2, duplicate.** `gh workflow run ws-release.yml`. Expected: `plan` reports `duplicate`; no new release. `pin` reports `changed=true` (it compares with `main`, which has no pin in this phase) and regenerates the same content, so the PR's head commit tree is unchanged and no second PR appears.
- [ ] **Step 5: Criteria 5, 6, 11 in CI.** On the pin PR, `pinned-binary` is green for EL8, EL9 and Windows with `ok cold`, `ok no-runtimes`, `ok tamper`, `ok scratch-config`. A `FAIL cold` or `FAIL scratch-config` is a return-to-design condition.
- [ ] **Step 6: Second release with an injected failure.** Open a PR that bumps `crates/ws` to `0.0.2` (change: `check-repo` also prints the directory it was given). Confirm on that PR that `version-rule` prints `compared against ws-v0.0.1` and passes; push a commit without the bump first to see it fail, then add the bump. **OWNER:** `gh variable set WS_RELEASE_INJECT_FAILURE --body draft`, merge. Expected: the run fails in `publish`; `gh release view ws-v0.0.2` shows a draft; no `ws-v0.0.2` tag; the pin PR still names 0.0.1. **OWNER:** `gh variable delete WS_RELEASE_INJECT_FAILURE`, then `gh run rerun --failed`. Expected: published 0.0.2, the same pin PR now names 0.0.2 (replaced, not stacked).
- [ ] **Step 7: Criterion 9.** The pin PR's `pinned-binary` run now reports `ok prune`.
- [ ] **Step 8: Daily run.** After the next scheduled run, record that it ended `duplicate`, published nothing, and left one pin PR with an unchanged tree.
- [ ] **Step 9: Commit** the evidence file on a branch, open a PR.

### Task 7: Host checks, the Rust pin, and the verdict

**Files:**
- Modify: `docs/superpowers/specs/2026-12-04-ws-phase0-evidence.md`
- Modify: `docs/superpowers/specs/2026-12-04-ws-rust-design.md` (Appendix A4 commands replaced by the ones that were actually run; section 15 updated)
- Modify: `.github/workflows/ws-release.yml` (remove the `WS_RELEASE_INJECT_FAILURE` step)

- [ ] **Step 1: Write the host commands.** From the pin PR's branch, for each host: export that branch's tree to a scratch directory, point a scratch `XDG_CONFIG_HOME` and scratch `MISE_DATA_DIR`/`MISE_CACHE_DIR`/`MISE_STATE_DIR` at it, install the one tool, run `ws-spike --version`, list `installs/`, delete the scratch directory. Nothing under the real `~/.config/mise`, `~/.local/share/mise` or `%LOCALAPPDATA%` changes. Run them on WSL here (the agent may: scratch only). Expected: the pinned version line.
- [ ] **Step 2 (OWNER): EL8 directory-account host and Windows.** Run the same commands; on Windows from Windows PowerShell 5.1. For criterion 8 the placeholder exits at once, so a running program is simulated by holding its file open the way a running image is held: in a second window run `$f=[IO.File]::Open('<path to 0.0.1 ws-spike.exe>','Open','Read','Read'); Read-Host`. Then install 0.0.2 into the same scratch data dir and confirm both version directories exist and 0.0.1 still runs. Label the result `verified (held-open file, not a running process)`; the real running-process case is re-tested in phase 4. Record any endpoint-security prompt, block or quarantine as the result and stop; do not work around it.
- [ ] **Step 3: Criterion 7, hook before the tools phase.** In a container, with the pin PR's tree at `~/.config/mise` and a scratch `[hooks]` override that runs `ws-spike --version` as `pre-dotfiles`, run `mise bootstrap --only dotfiles --dry-run` and then for real inside the container. Expected: the version line appears before any tool install. Label it `verified (container)`.
- [ ] **Step 4: Criterion 10.** In a scratch home with a copy of the checkout: (a) `mise -C <home> install --dry-run` lists no `rust`; (b) with `MISE_IDIOMATIC_VERSION_FILE_ENABLE_TOOLS=rust` set for the command only, `mise -C <checkout> install rust` under `locked = true`: record success or the exact error; (c) note Task 1 step 1's result. Write the recommendation for how developers get the toolchain from what was observed. No setting is changed in `config.toml`.
- [ ] **Step 5: Verdict.** In the evidence file, a table of the eleven criteria with label and result, the list of what is `not testable here` (native non-WSL EL9; anything the owner could not run), and one of: "proceed to phase 1" or "return to design: <criterion and observation>".
- [ ] **Step 6: Remove the failure-injection step.** The workflow file is a release input, so the same PR bumps `crates/ws` to `0.0.3`; its release is one more unattended run of the lifecycle, recorded in the evidence file. Run `cargo test -p wsdev` and `mise run lint`, commit, push, hand the PR to the owner. The draft pin PR stays open and unmerged; phase 1 decides its fate.

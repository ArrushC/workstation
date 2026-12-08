---
name: project-ws-rust-migration
description: State of the ws-in-Rust migration: phase 1 (the dotfile core) finished with stage 9.2 on 2026-12-06; phase 2 needs the owner's explicit approval
metadata:
  type: project
---

The first-party workstation logic is moving to one Rust program, `ws` (`crates/ws`), that mise installs from this repository's GitHub releases. Design: `docs/superpowers/specs/2026-12-04-ws-rust-design.md`. Phase 1 plan, evidence and final assessment: `docs/superpowers/plans/2026-12-04-ws-phase1-dotfile-core.md`, `docs/superpowers/specs/2026-12-04-ws-phase1-evidence.md`, `docs/superpowers/specs/2026-12-06-ws-phase1-assessment.md`.

State on 2026-12-06: phase 1 is done through stage 9.2 (PR #200). The eight dotfile commands (`edit`, `diff`, `status`, `record`, `update`, `baseline`, `apply`, `reconcile`) and both bootstrap hooks exist only in the binary; their Python is deleted. `scripts/ws` is what the binary forwards to (palette, open, help, completion and the workflow commands). `ws.py` still bridges shells opened before stage 9.1 to the pointer; it goes in phase 2.

**Why:** the owner approves each stage and phase explicitly, merges each PR by saying so, and wants evidence separated from inference.

**How to apply:**
- Do not start phase 2 (or any further port) without the owner's explicit approval in the conversation. Do not merge a PR, a pin PR included, without it.
- A change that can affect the shipped executable (`RELEASE_INPUTS` in `crates/wsdev/src/release.rs`: `crates/ws/src` with everything it embeds, `crates/ws/build.rs`, `crates/ws/Cargo.toml`, `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `.cargo/config.toml`, `.github/workflows/ws-release.yml`) needs a version bump in `crates/ws/Cargo.toml`, publishes a release when merged, and is followed by the pin PR (`automation/ws-pin`). A change only under `crates/ws/tests` needs none (the owner's decision, 2026-12-07; design `docs/superpowers/specs/2026-12-07-ws-release-policy-design.md`). A `#[cfg(test)]` module inside `src` counts as `src`: put a new test that needs no private access in `crates/ws/tests`. Never embed a file from outside `src` (`wsdev::boundary`), and never relax the gate (`ws check-repo`) or this rule to avoid a release.
- A change the pinned binary must accept (hook files, config tables, `[env]`, `[settings]`) needs the release that knows it first, then its pin, then the change.
- No Rust toolchain is installed on the hosts. For development: `mise run rust-toolchain` in the checkout (the one command that runs mise with lock mode off); it must never touch ordinary provisioning.
- Python tests that run a dotfile command need `WS_BIN`; a fixture puts a script that starts the binary at a pointer path, never a link to it (a test wrote through such a link and overwrote the binary, 2026-12-06).
- A stand-in "binary" in a shell-level test (`scripts/test-config-nu.sh`, the PowerShell fixture) that hands everything to `ws.py` cannot serve a dotfile command: grep the shell tests, not only the Python, when changing what the Python serves.
- Release-policy verification: closed by the owner on 2026-12-08 on #208's merge-time evidence (no release started, state `duplicate`). No scheduled run saw the stage-2.0-only tree before 0.1.12 was published; do not manufacture a change to observe it, note it at the next natural test-only change.
- Phase 2 stage 2.1 (native `ws complete`, 0.1.12) is released, pinned and deployed on the three hosts (2026-12-08). The Python's completion stays until the owner authorises its deletion, which is a separate repository-only PR (dependency audit, coverage map, old-shell bridge check). Stage 2.2 is not authorised. Evidence and open findings (Windows LF/CRLF, the PowerShell completer's arguments on 7.7, `ws-bench.ps1` and `~`): `docs/superpowers/specs/2026-12-07-ws-phase2-evidence.md`.
- Deliberate differences from the Python must be recorded with what each side does; the owner approved TOML 1.1 in `projects.toml` (what we ship for that file stays TOML 1.0 while a Python reads it).
- The worktree is `~/worktrees/ws-phase0`.
- Never type keys into an interactive shell in a real home to test completion (2026-12-08): with a completion menu open, Ctrl-C closed the menu and left the line, the next typed word was appended and run, and `ws edit ~/.zshclear` added an entry to the live `config.toml` on WSL and RHEL (repaired). Use a scratch home, or close the terminal instead of typing after Ctrl-C.

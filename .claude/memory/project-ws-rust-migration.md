---
name: project-ws-rust-migration
description: State of the ws-in-Rust migration: phase 0 (distribution spike) done 2026-12-04, phase 1 needs the owner's explicit approval
metadata:
  type: project
---

The first-party workstation logic is moving to one Rust program, `ws`, that mise installs from this repository's GitHub releases. Design: `docs/superpowers/specs/2026-12-04-ws-rust-design.md`. Phase 0 evidence and verdict: `docs/superpowers/specs/2026-12-04-ws-phase0-evidence.md`.

State on 2026-12-04: phase 0 is complete (releases `ws-v0.0.1` to `ws-v0.0.3` hold a placeholder binary named `ws-spike`). Nothing on any workstation changed: `config.toml` does not pin the tool, and the Python `ws` is untouched.

**Why:** the owner approved the design and phase 0 only, and asked to approve each later phase explicitly.

**How to apply:**
- Do not start phase 1 (or any port) without the owner's explicit approval in the conversation.
- PR #175 (`automation/ws-pin`, opened by the GitHub App) is a draft that must stay unmerged until phase 1 decides its fate; the daily `ws-release` run leaves it alone.
- A change to a release input (`crates/ws/**`, `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `.cargo/config.toml`, `.github/workflows/ws-release.yml`) needs a version bump in `crates/ws/Cargo.toml` and publishes a release when merged.
- No Rust toolchain is installed on the hosts. For development: `MISE_LOCKED=0 MISE_LOCKFILE=false MISE_IDIOMATIC_VERSION_FILE_ENABLE_TOOLS=rust mise install rust` in the checkout (mise refuses it under `locked = true`); the owner accepted this as a development-only exception that must never touch ordinary provisioning.
- The spike's worktree is `~/worktrees/ws-phase0`.

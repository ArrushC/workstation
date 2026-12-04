---
name: project-global-orchestration
description: "The user works in git AND SVN (company SVN on remote Linux dev servers). Personal Claude Pro is authorized for company SVN code; DeepSeek and other providers are not. ws-agent (queued agent jobs, the DSH super-agent adoption) was removed 2026-12-03 as not useful."
metadata:
  type: project
---
Facts the repo doesn't record:
- The user's SVN codebases are company code, mostly on **remote Linux dev servers** (Zed points at `/data/svn/...`), not in WSL. Anything remote means the same workstation deployment on that host (`wsu`); explain mechanism, permissions and impact before doing anything remote, and don't install services there unnecessarily.
- **Authorization (user, 2026-11-06):** their personal claude.ai Pro login is authorized for company SVN code, including headless/agent workflows. Proprietary code must NOT go to DeepSeek or any other provider without separate authorization. No automatic commit/push/merge/remote writes: each needs explicit approval.
- `svn diff --git` alone breaks `svn patch` on moves (svn 1.14): add `--show-copies-as-adds`.
- Deploy gotcha: git won't check out a branch in the live checkout (`~/.config/mise`) while a worktree has it checked out, so `switch` fails and a chained `&& wsa` never runs. Detach the worktree first (`git switch --detach` there), then verify the deploy from the files.

History, in one line: `ws-agent` (queued headless Claude/Codex jobs, a `serve` loop over SVN and GitHub, inbox, publishing, panel; built 2026-11-06 to 2026-12-01 as an adoption of the DSH super-agent framework) was removed on 2026-12-03 because the user judged the whole thing useless (their word). Its leftovers were cleared from WSL, Windows and atc-cache-dev10 on 2026-12-03. What stayed: the global `## Orchestration` section (work directly or with subagents, never ask the user to pick a mode) and its SVN rule, pueue, bubblewrap, subversion, the read-only svn/git permission rules.

**Why:** the user wanted "global, automatic, VCS-independent orchestration", then found the queued-job system not worth having.
**How to apply:** don't propose rebuilding a job queue, a watcher service or a DSH-style agent unless the user asks; see [[feedback-use-pr-review-workflow]] for landing changes and [[feedback-sudo-not-passwordless]] for the svn/dnf install path.

---
name: feedback-destructive-mistakes
description: After an accidental destructive operation, stop, preserve evidence and report before any corrective change; scope fixture searches
metadata:
  type: feedback
---

After an accidental destructive operation (even in my own worktree, even of tracked files
that git can restore), stop, preserve the evidence and report to the owner **before** any
corrective change. Do not restore first and report after.

**Why:** in stage 2.6a step 0 (2026-12-15) a file search ran from the checkout's root and
deleted 471 accepted `*.windows.snap` fixtures; I restored them from git at once and
reported afterwards. The owner accepted the restored state but did not authorise it in
retrospect, and restated the rule.

**How to apply:** scope every fixture search to the intended directory (never `.`); keep
read-only listing apart from any deletion (list first, check the list, then delete from that
list only); never combine a search and `rm`/`-x rm` in one command. See
[[project-ws-rust-migration]].

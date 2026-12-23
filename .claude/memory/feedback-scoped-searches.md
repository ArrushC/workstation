---
name: feedback-scoped-searches
description: Searches and file walks only in named local directories the task needs; never from /, a whole home or across mounts. A search from / set off a corporate NFS automount
metadata:
  type: feedback
---

Every search or walk over files (`fd`, `rg`, `find`, `du`, a glob with `**`, a script's own walk) names a
known local directory that the task needs: a worktree, the session's scratch directory, a named tool's own
directory. Never `/`, a whole home directory, `/mnt`, a network share, or a link into an unknown place.
`--exclude` and `--one-file-system` are no substitute: the look at a mount point can be what mounts it.
Applies to every delegated agent and reviewer: put it in the brief (CLAUDE.md, "Searches stay in named
local directories").

**Why:** 2026-12-23, `fd … / --exclude proc`, run to find a crate whose directory was known, reached an
automount of a corporate NFS server; the server refused, and the mount unit was left failed. The second time
(2026-12-16 was the first, [[feedback-script-generation-isolation]]). Evidence: phase 3 evidence, "Incident:
a search from the root of the file system reached a network mount".

**How to apply:** ask a tool's configuration where its files are; if the place is not known, stop and say so.
After such an incident do not inspect, retry, reset or repair the mount. Say "unchanged" only of what was
compared, by name. Related: [[feedback-destructive-mistakes]], [[project-ws-rust-migration]].

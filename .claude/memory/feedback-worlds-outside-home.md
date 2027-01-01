---
name: feedback-worlds-outside-home
description: Anything that starts the real mise for a demonstration runs in a sandbox where the live checkout, the real home and the network are absent; comparing afterwards is only detection
metadata:
  type: feedback
---

A demonstration that starts the real mise runs in namespaces of its own (bubblewrap): the real home, the live checkout and the network don't exist there, everything mounted is read-only but the one world, the repository is an independent clone (a linked worktree shares the live `.git`), remotes are made-up local ones. The first program in it checks the mounts, rights and network as they are, and the demonstrations refuse to start anywhere else. Before each changing command the real mise is asked what it finds (`config ls`, `tasks ls`, `dot status`, all `--json`), and each path has to lie in the world. First show with a decoy that an escape is refused.

**Why:** on 2026-12-30 a script sourced another one that set the same variable (`F`), so the worlds were made below the real home. With a scratch `HOME`, scratch mise directories and a written-out environment the update demonstration still found the live `~/.config/mise` and ran its `tasks/update`: `git pull` in the owner's checkout. The owner: a comparison after each step "is useful for detection, but it cannot prevent damage" (evidence, "A demonstration that reached the live checkout"). The pull had a second effect a day later: the pre-commit hook's `mise run lint` installed the version that the checkout then pinned.

**How to apply:** also for demonstrations that passed before in another place. In a script that sources another one, set its own names afterwards. For a commit set `MISE_TASK_RUN_AUTO_INSTALL=false`, best with mise's store and the live checkout mounted read-only. Read a comparison whole, never its last lines. A counter in a demonstration has to be seen to count: one that left out paths by their ending hid the copies it was there to find. See [[feedback-scoped-searches]].

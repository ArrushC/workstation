---
name: feedback-count-before-applying
description: Under a size checkpoint, make the change in a scratch copy, format it, count it, and apply it only if it fits; never write a large part and count afterwards
metadata:
  type: feedback
---

Where the owner has set a limit on production lines, a change is made in a scratch copy, formatted, counted there
(committed, uncommitted and untracked files together), and applied to the implementation's worktree only if the sum
fits. The count before and after each change is written down. At the limit the work stops, also in the middle of a
task. Never compress code, drop a safeguard, move code into tests or change the way of counting to get under it.

**Why:** in stage 3.1a two checkpoints were passed (2,627 lines at 2,300, 3,441 at 3,350), each time because a part
was written in one pass and counted then. The owner asked for enforcement by a program.

**Permanent for the rest of the migration** (the owner, 2026-12-28); 3.1a's ceiling is 3,800 and its program is frozen.

**How to apply:** build the check before the first line of the change, and show that it refuses a change that is over,
with the worktree unchanged. Keep it outside the repository unless the owner asks for it there.
Related: [[project-ws-rust-migration]].

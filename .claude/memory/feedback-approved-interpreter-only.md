---
name: feedback-approved-interpreter-only
description: Python is started by the approved absolute path only, and the runner enforces it: it stops before starting anything when the path is missing, and a tripwire on PATH voids the run
metadata:
  type: feedback
---

In work under the owner's isolation rules an interpreter is started by its approved absolute path, never as `python`,
`python3`, `py` or `uv`. This is enforced by the test runner, not remembered: it takes the path as a required
argument and stops before it starts anything if it is missing or another; tripwires of those names come first on its
`PATH`; one start of a tripwire makes the whole run "no result", whatever passed. A test that skipped itself counts as
not run, never as passed.

**Why:** three slips in stage 3.1a (2026-12-26 and 27). A bare `python3 -c`, then a runner that did not set
`WS_TEST_PYTHON`: five tests found a debugger's wrapper of that name, which ended with 127, said "skipped" and
passed. The third came in the demonstration of the remedy itself, with the `PATH` left as it was.

**Permanent for the rest of the migration** (the owner, 2026-12-28).

**How to apply:** put the tripwires in place before the first experiment, the ones about the tripwires included. Give
every delegated agent and reviewer the same rule; a reviewer starts nothing.
Related: [[feedback-script-generation-isolation]], [[project-ws-rust-migration]].

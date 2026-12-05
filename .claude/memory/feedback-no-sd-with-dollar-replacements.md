---
name: no-sd-with-dollar-replacements
description: never use sd (or sed) to write a replacement containing `$`; it turned rm -rf "${T:?}/…" into rm -rf "/" in a test script that was then run
metadata:
  type: feedback
---

Do not use `sd` to write shell text that contains `$` in the replacement (`${T:?}`, `$1`, `$HOME`). `sd` reads `$name` and `${name}` in a replacement as capture groups and silently substitutes the empty string.

**Why:** on 2026-12-05, fixing a shellcheck SC2115 warning in `scripts/test-ws-pin.sh`, `sd 'rm -rf "\$T/\$1"' 'rm -rf "${T:?}/${1:?}"'` produced `rm -rf "/"`, and the test was run straight after. GNU rm's `--preserve-root` refused, so nothing was lost, but only by that default. This is my (Claude's) own mistake, recorded in the session, not something the user asked for.

**How to apply:** edit shell files with the Edit tool or a Python `str.replace` with an exact-count assertion. After any scripted edit that touches an `rm` line, read the line back before running anything. Never run a script whose `rm -rf` line was just rewritten without looking at it.

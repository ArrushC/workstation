---
name: feedback-script-generation-isolation
description: Generating scripts or test content is inside the isolation boundary: quoted heredocs, file tools, no interpolation into executable content, validated program identities
metadata:
  type: feedback
---

Generating a script or test content is part of the test, and must be as isolated as running it.
Write literal content (source, scripts, Markdown) with the file-editing tools; where a shell must
write it, quote the heredoc delimiter (`<<'EOF'`). Pass dynamic values as explicit arguments, never
interpolated into executable content; no `eval`, `source` or command substitution to interpret
generated content. Generate and run inside an isolated environment that cannot reach the
production `ws`, `hc`, `zoxide`, `mise` or other workstation tools; check each program's identity and
the environment overrides before running a generated script. `bash -n` proves nothing about what
runs. Applies to every delegated agent and reviewer (CLAUDE.md, "Generating scripts and test
content").

**Why:** 2026-12-16, an unquoted `python3 - <<EOF` heredoc writing a measurement script contained
the backquoted words `ws resume --json`; the outer shell ran them twice against the real home
(the installed 0.1.18 forwarded to the real Python, which very probably asked the real herdr-core
and set off an NFS automount that failed). Evidence: phase 2 evidence, "Incident: an unquoted
heredoc ran `ws resume --json` against the real home" (the corporate names withheld there).

**How to apply:** before any shell command that writes content containing backquotes, `$(`, `$`
or quotes, use the Write/Edit tools instead, or a quoted delimiter; run generated scripts under
`env -i` with a PATH that holds no workstation tool, and check the programs they start.
Test drivers (the owner's rule, 2026-12-17) never derive terminal input from captured console
output, screen contents, the clipboard or another command's output; prefer direct process
invocation, explicit argument arrays, redirected input and controlled scripts; a console test,
only where genuinely necessary, uses an independently established test-owned console, a verified
process identity and explicitly authored literal input; never a live owner-operated shell; no
automated scratch session works in a system directory (not even a subshell resolving a path:
use `realpath -e`). In PowerShell no two variables may differ only in case (`$dump` is `$DUMP`:
on 2026-12-17 a validation driver typed a 77,000-character captured screen into a scratch pwsh
that way). The Bash tool's shell is zsh: an unquoted `$var` is not word-split there.
Related: [[project-ws-rust-migration]].

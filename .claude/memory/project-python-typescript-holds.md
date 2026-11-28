---
name: project-python-typescript-holds
description: Why the python 3.15 and TypeScript 7 bumps are held (both built and tested 2026-11-28, both regress), and what would unblock each.
metadata:
  type: project
---

Both bumps were built and tested on 2026-11-28 and parked; local branches `python-3.15` and
`typescript-7` hold the working changes (the user asked to keep them).

- **TypeScript 7** (`tsc --lsp --stdio` replacing typescript-language-server): builds, and hover,
  definition, references and pull diagnostics work. But the server never pushes diagnostics
  (microsoft/typescript-go#4297 closed unmerged), and Claude Code 2.1.332 and helix 25.07.1 only take
  pushed ones (anthropics/claude-code#101041 open). Neovim 0.12 is fine. Unblocked when Claude Code
  pulls diagnostics. Its test harness must answer the server's own requests and send `shutdown`
  without `params`.
- **Python 3.15**: python-env builds and imports with duckdb 2.0.1. harlequin 2.18.0 needs
  tree-sitter<0.27, which has no cp315 wheel, and mise installs pypi: tools with `--no-build`, so
  harlequin's install fails and so would every `ws update` (tconbeer/harlequin#1119 open).

**Why:** I had told the user both were resolvable from metadata alone; only a real build and install
showed otherwise.
**How to apply:** before calling a held bump resolvable, install it for real and exercise each
consumer (Claude Code's LSP, helix, every pypi: tool), not just the package metadata.

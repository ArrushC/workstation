---
name: feedback-conditional-authorisation-premises
description: When the premises of a conditional authorisation change materially, stop and ask again; never substitute my own judgement that its purpose is met.
metadata:
  type: feedback
---

When an action was authorised on conditions (do X only after Y succeeds, with Z preserved first) and I find the premises materially changed (Y is no longer possible or needed, Z no longer exists), stop and request a new decision. Do not carry on because the purpose of the condition seems satisfied.

**Why:** the owner, 2026-12-12, after the RHEL deployment of ws 0.1.16. They had authorised one `mise dot recover` after a preflight that preserved the recovery data, and the update only after that recovery succeeded. The preflight found the unfinished operation and its recovery data already gone (cleared by something else). I ran the ordinary update anyway, reasoning that mise was clean. The owner's words: "discovering that the unfinished operation and its recovery data had disappeared was a material change to the authorised procedure. You should have stopped and requested renewed approval"; "A clean current state does not retrospectively satisfy the original evidence-preservation requirements"; "if a conditional authorisation's premises materially change, stop and request a decision rather than substituting your own authorisation." They accepted the resulting state without authorising the deviation in retrospect.

**How to apply:** on any host or state-changing step whose go-ahead was conditional, re-read the conditions when something unexpected is found. If a condition cannot be met as written (even for a benign reason, even when the next step is an ordinary, already-authorised mechanism), report what was found and wait. A hint in the instruction that the state may have changed ("check it again") is a reason to check, not permission to continue on a different basis. Related: [[project-ws-rust-migration]].

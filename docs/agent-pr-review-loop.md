# Scheduled Claude review for the Coding Mammoth fork

This handoff check runs alongside the existing maintainer review and validation.
It documents the wait for the configured scheduled reviewer; it does not
configure or activate a task, change upstream policy, or add a new mandatory
Codex gate.

1. Record the full head SHA and when that head first became reviewable. Start
   a two-hour window when the PR opens as Ready, is marked Ready, or receives a
   new head while Ready. A new reviewable head starts a fresh window. An
   initial Draft does not start the window. Keep the first start if the same
   commit becomes Ready again. Continue the existing `make check`, `make test`
   and any configured Codex review during the wait.
2. Use the configured Claude reviewer identity for the runner, currently
   `cm-claude-enterprise[bot]` on Enterprise. Read all pages of GitHub reviews
   and the PR conversation for that reviewer's scheduled result. Its body must
   include `<!-- cm-claude-review head=<full head SHA> -->` with the exact
   current SHA. For a submitted GitHub review, also verify the review's commit.
   Reuse an existing scheduled review if the same commit becomes Ready again.
3. Read inline threads and earlier reviews for findings that still apply.
   Verify findings against the current source. Fix actionable findings, explain
   findings that do not apply with evidence, and link a follow-up for separate
   work. The deadline limits waiting for Claude, not resolving actionable
   findings.
4. At the two-hour deadline, re-read the head and all review results. A changed
   reviewable head has its own new window. If the current-head Claude review
   is missing, report that outcome, the full head, window start and deadline,
   and available validation to Jelle for the merge decision. Silence adds no
   approval. Include any Claude review that arrives before handoff.

The existing maintainer review, validation, compatibility and merge rules still
apply. This check grants no merge, auto-merge, release or production authority.

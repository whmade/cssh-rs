---
name: delete-comment
description: Review the comments still held by the comment ratchet - categorise each as tautology, stale, excuse or decision record, delete what does not earn its place, file issues for excuses, and lower the baseline.
argument-hint: "[path prefix to limit the pass]"
disable-model-invocation: true
---

# Delete comments

Code comments are banned in this repo (`## Comments` in `AGENTS.md`).
`xtask/comment-baseline.toml` is the ratchet: it holds the comments not
yet removed. This pass reviews them and turns the ratchet down.

Scope: the comments under the path prefix in `$ARGUMENTS`, or every
counted comment when it is empty. Keep all working files in
`.scratch/delete-comments/` (gitignored).

## 1. Inventory

Run `cargo xtask check-comments --list`, keep the lines in scope, and save
them as `.scratch/delete-comments/inventory.txt`. Its line numbers are the
original ones every later step refers to.

Done when: the inventory file exists and holds one line per counted
comment line in scope.

## 2. Categorise and act

A run of consecutive comment lines is one comment. Read each in its
surrounding code, give it exactly one category, and act:

| Category        | Meaning                                                                                                                                                                                                                          | Action                                                      |
| --------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------- |
| Tautology       | Repeats what the code says: paraphrases the next line, narrates steps, labels a section, restates a function or test name.                                                                                                     | Delete.                                                     |
| Stale           | Refers to code, behaviour, files, issues or plans that no longer match the repo; commented-out code. Confirm with a search before calling it stale.                                                                            | Delete.                                                     |
| Excuse          | Licenses a shortcut in our own code that should be fixed rather than explained: TODO/FIXME, "for now", "temporary", a sleep papering over a race, acknowledged duplication, a test that cannot assert what it claims.          | Delete, and draft an issue (step 3).                        |
| Decision record | A non-obvious why a reader needs at that exact spot: a platform or third-party quirk (ideally with a source URL), an ordering or shared-state invariant, a magic number, a byte layout, a security reason.                     | Keep verbatim, in place. Cross-cutting? ADR candidate (step 4). |

The bar for a decision record: deleting it would lead a competent reader
at that spot to "fix" the code into a bug, or to spend real time
rediscovering the reason. Merely useful context is a tautology. A
workaround forced by Windows, GitHub or a third-party tool is a decision
record; a shortcut in our own design is an excuse.

A comment can split across categories: delete its tautological sentence
and keep the decision record beside it.

Edit comments only, leaving code and string contents untouched. A
trailing comment loses only its comment part. YAML block scalars and
Python blocks stay valid, and YAML, Python, TOML and Robot files keep
single blank lines (rustfmt tidies Rust).

Record every comment as one row of a ledger in `.scratch/delete-comments/ledger/`:
original location, its first ~80 characters, category, action, and the
reason in at most 15 words. The ledger is what the user reviews.

With more than ~150 comment lines in scope, fan the files out by area to
parallel subagents. Give each this step verbatim and its own file list;
each writes its own ledger file and returns its excuse drafts and ADR
candidates.

Done when: every inventory line has a ledger row, and
`cargo xtask check-comments --list` shows only decision records in scope.

## 3. Excuses become issues

Draft one issue per root cause through the draft gate in
`docs/agents/issue-tracker.md`, as
`.scratch/delete-comments/issues/NN-<slug>.md`. Title `<scope>: <summary>`.
The body names the file and the enclosing function or job (line numbers
drift), quotes the deleted comment verbatim, and states the problem and a
proposed fix. Publish only after the user approves the drafts.

Done when: every excuse row in the ledger names its draft, or after
publishing, its issue number.

## 4. ADR candidates

An ADR is for a hard-to-reverse, cross-cutting trade-off that would
surprise a reader without context (`/domain-modeling` has the full bar).
Show the candidates to the user with your recommendation. Write each
approved one as `docs/adr/NNNN-<slug>.md` in the style of the existing
ADRs, then delete its comment. Every other candidate stays in place as a
decision record.

Done when: every candidate is either an ADR with its comment deleted, or
kept.

## 5. Turn the ratchet

Run `cargo fmt`, then `cargo xtask check-comments --update-baseline` and
`cargo xtask check-comments`. Work through the Completion Checklist in
`AGENTS.md`, commit with `/workflows:commit`, and open the PR with
`/workflows:github-pr`, labelled `no-news-fragment-needed`.

Done when: `cargo xtask check-comments` passes, and the baseline's total
dropped by exactly the number of comment lines the ledger records as
deleted.

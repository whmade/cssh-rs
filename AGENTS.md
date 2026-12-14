# cssh-rs - Agent Instructions

## Project Overview

cssh-rs is a Rust-based cross-platform cluster SSH tool. It enables users to SSH into
multiple hosts simultaneously with synchronized keystroke distribution.

## Architecture

- **Daemon-Client Model**: One daemon process coordinates multiple client processes
- **Process Isolation**: Each SSH connection runs in its own console window
- **Focus-Based Input**: Keystrokes go to all clients when daemon focused, single client when client focused
- **Windows-Native**: Deep integration with Windows APIs for terminal and registry management

## Key Design Philosophy

- **Cross-Platform via Trait Abstraction**: Platform-specific behaviour is hidden behind the `cssh-rs-platform` trait, with per-OS implementations in `cssh-rs-platform-windows`, `cssh-rs-platform-linux`, and `cssh-rs-platform-macos`
- **User Experience**: Automatic configuration generation, sensible defaults, graceful degradation
- **Configuration-Driven**: TOML-based configuration with auto-generation of defaults
- **Safety First**: Extensive use of Result types and proper error handling

## Project Structure

- **Binary**: `cssh-rs.exe` - Main executable with CLI interface (`cssh-rs/src/main.rs`)
- **Library**: `cssh_rs_core` - Core functionality (`cssh-rs-core/src/lib.rs`, `cssh-rs-core/src/cli.rs`)
- **Protocol crate**: `cssh-rs-protocol` - wire protocol between daemon and clients (`cssh-rs-protocol/src/lib.rs`)
- **Platform crate**: `cssh-rs-platform` - platform-abstraction trait definitions (`cssh-rs-platform/src/lib.rs`)
- **Linux platform crate**: `cssh-rs-platform-linux` - Linux trait implementations; scaffolded with `unimplemented!()` stubs until M4 (`cssh-rs-platform-linux/src/lib.rs`)
- **macOS platform crate**: `cssh-rs-platform-macos` - macOS trait implementations; scaffolded with `unimplemented!()` stubs until M5 (`cssh-rs-platform-macos/src/lib.rs`)
- **Modules**: `cssh-rs-core/src/client/`, `cssh-rs-core/src/daemon/`, `cssh-rs-core/src/utils/`
- **Tests**: `cssh-rs-core/src/tests/` with component-based organization (`test_*.rs` naming)
- **xtask**: `xtask/` - Developer automation tasks (README checks, social preview)
- **Config**: `.config/` - grouped, shared marker files consumed by both
  `xtask` and CI. Each area gets a `.config/<group>/` subdirectory holding
  `<identifier>.<kind>` files, where `<kind>` is `version` or `regex` and
  each file contains a single trimmed line (a pinned tool version or a
  regex). When pinning tools for a new area, add a new group subdirectory
  rather than overloading an existing one. Cross-cutting toolchain pins
  consumed by multiple groups live at `.config/<identifier>.<kind>`
  directly (e.g. `.config/python.version`) so consumers share a single
  source of truth.

## Build & Test Commands

```sh
cargo build                 # build
cargo fmt                   # format (run before submitting)
cargo lint                  # clippy (alias defined in .cargo/config.toml)
cargo test                  # unit + integration tests
cargo doc-tests             # documentation tests
cargo xtask check-typography # ASCII-punctuation lint
cargo xtask check-comments    # comment-ban ratchet
```

Always run `cargo fmt`, `cargo lint`, and both test commands before considering any task complete.

## Code navigation

Use the LSP tool (rust-analyzer, from the `rust-analyzer-lsp@whmade`
plugin) for references, implementations, and types of Rust symbols. It
has two blind spots:

- **Other platforms**: it sees only code compiled for the host OS, so
  items behind `#[cfg(target_os = ...)]` for another OS, such as the
  `cssh-rs-platform-linux` and `cssh-rs-platform-macos` impls, are
  missing from its results. Answer cross-platform questions with Grep.
- **Indexing**: for the first seconds of a session it returns no
  references and no hover. Retry before trusting an empty result.

## Workflow skills

The `/workflows:commit`, `/workflows:github-pr`, `/workflows:scrutinize`
and `/workflows:delete-comment` skills come from the `workflows@whmade`
marketplace plugin, enabled in `.claude/settings.json`. They are generic
and read the repo-specific conventions documented below (`## Code style`
and its `### Comments`, `## Testing`, `## Commit conventions`,
`## Pull requests`).

## Agent skills

Configuration for the `mattpocock-skills` plugin, enabled in
`.claude/settings.json`.

### Issue tracker

GitHub issues on `whmade/cssh-rs`. Every text a skill writes there
(issue, comment, body or title edit) is drafted under `.scratch/` and
published only once the user approves it. See
`docs/agents/issue-tracker.md`, plus these cssh-rs rules:

- **Title**: roadmap work is `[M<n>] <summary>`.
- **Milestone**: roadmap work carries its `M<n>: ...` milestone, a
  sub-issue takes its parent's, and any other issue gets one only when
  the user assigns it. Draft it in the issue's `index.md` entry, create
  with `--milestone "<full milestone title>"`, and add `milestone` to
  the `--json` fields when reading or listing issues.
- **Board**: right after an issue gets a v1 milestone (`M0` to `M10`),
  at creation or later, run
  `gh project item-add 1 --owner whmade --url <issue-url>` to put it on
  the "cssh-rs v1 Roadmap" board. The call needs a token with Projects
  write; when it fails on permissions, give the user the issue URL to add
  by hand.

### Triage labels

The five default role labels. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: `GLOSSARY.md` and `docs/adr/` at the repo root. See
`docs/agents/domain.md`.

### Releases

An issue on `whmade/baseline` requests a release of this repo. Before
releasing, read `docs/agents/releases.md`.

### Repo overrides

These replace the matching step of any plugin skill:

- **Commit**: write every message with `/workflows:commit`, including
  the commit `/implement` makes.
- **PR body**: the commit message, via `/workflows:github-pr`, in place
  of the `pr` skill.
- **Review**: a skill's "code-review" step is
  `mattpocock-skills:code-review` against `origin/main`; run the
  Completion Checklist before committing.
- **Research findings**: one comment on the related issue, as described
  in `docs/agents/issue-tracker.md`; that comment is the only artifact.

## Code style

Do NOT use decorative or "smart" Unicode punctuation anywhere in the
repo - not in code, comments, docstrings, commit messages, PR
descriptions, or markdown docs. Use the ASCII equivalent:

- em-dash and en-dash -> single `-` (NEVER `--`)
- smart quotes        -> `'` or `"`
- ellipsis            -> `...`
- arrows              -> `->`, `<-`, `=>`, etc.
- bullet / middle-dot -> `-` or `*`
- non-breaking space  -> regular space
- math glyphs         -> ASCII operators (`x`, `/`, `>=`, `<=`, `!=`)

Emoji in user-visible output (e.g. CI workflow logs) are fine.

This is enforced by `cargo xtask check-typography`, which runs in the
pre-commit hook and CI. If the check fails, fix the offending
characters - do NOT add to the allowlist.

### Docstrings

- **Public items** (`pub fn`, `pub struct`, public consts) and trait methods:
  one-sentence imperative summary (`Return the ...`, not `This function
  returns ...`), plus `# Arguments` and `# Returns`. The `# Arguments` block
  is load-bearing - keep it even when trimming other parts of a docstring.
- **`# Examples`**: only for reusable utilities a caller invokes in isolation
  (see `cssh-rs-core/src/utils/windows.rs`). Do NOT add `# Examples` to trait methods, CLI
  entrypoints, protocol handlers, or any function whose behaviour is only
  meaningful inside its module.
- **`# Panics` / `# Errors`**: only when they actually apply. Omit otherwise.
- **Private helpers**: one-line doc if the purpose is non-obvious; skip
  entirely for trivial helpers, simple getters, single-expression wrappers.
- **Test functions, closures, trivial trait impls**: no docs.
- **Module docs** (`//!`): one line for typical modules. Multi-paragraph only
  when the module defines a protocol or wire format (see
  `cssh-rs-protocol/src/lib.rs`). All library modules use
  `#![doc(html_no_source)]`.

````rust
// GOOD
/// Return the console window handle for the current process.
///
/// # Arguments
/// * `pid` - Process ID whose console is being queried.
///
/// # Returns
/// `HWND` to the attached console, or `null` if none is attached.
pub fn get_console_window_handle(pid: u32) -> HWND { ... }

// BAD - narrates, restates the signature, invents an `# Examples` block for
// a function nobody calls in isolation.
/// This is a function that gets the console window handle. It takes a
/// process ID (a u32) and returns an HWND, which is a Windows handle to
/// the console window.
///
/// # Arguments
/// * `pid` - The process ID. This is a u32 representing the process.
///
/// # Returns
/// Returns the HWND.
///
/// # Examples
/// ```ignore
/// let hwnd = get_console_window_handle(std::process::id());
/// ```
pub fn get_console_window_handle(pid: u32) -> HWND { ... }
````

### Comments

Code comments are banned. `cargo xtask check-comments` enforces the ban
in the pre-commit hook and CI: it counts `//` and `/* */` in Rust and
JavaScript, `#` in Python, shell, YAML, TOML, Robot, `.gitignore` and
`.gitattributes` files (shell in YAML `run:` blocks, JavaScript in
`script:` blocks), and `rem` and `::` in batch files. Doc comments
(`///`, `//!`, `/** */`), Python docstrings, `// SAFETY:` blocks, tool
directives (`# noqa`, `# type: ignore`, `# shellcheck`, ...) and
shebangs do not count.

Carry the why in the code and its history instead:

- Names, types and small functions that state the intent.
- A test that pins the behaviour a comment would have explained.
- The commit message, for why a change was made.
- An ADR in `docs/adr/`, for a cross-cutting, hard-to-reverse trade-off.

The ban is a ratchet. `xtask/comment-baseline.toml` records how many
comment lines each file may still hold; the check fails when a file holds
more, and when it holds fewer so the baseline is stale. After deleting
comments, run `cargo xtask check-comments --update-baseline`, which only
ever lowers counts. `cargo xtask check-comments --list` prints every
counted comment.

Adding a comment is the rare exception, for a local decision record - a
platform quirk, an ordering invariant, a magic number - that a reader
needs at that exact spot: raise the file's count in the baseline by hand
and justify it in the commit message, so the reviewer signs it off.

`/workflows:delete-comment` reviews the remaining comments and deletes
those that do not earn their place.

## Development Patterns

### RAII Resource Management
- Use guard structs that restore Windows state on `Drop`
- Example: `WindowsSettingsDefaultTerminalApplicationGuard` restores registry on cleanup

### Async-First Architecture
- All I/O operations are async via Tokio to prevent blocking
- Use `#[tokio::main]` for async entry points
- Spawn separate tasks for independent operations

### Error Handling
- Use `Result<T, E>` for all fallible operations
- Log warnings for non-critical failures and continue execution
- Panic with descriptive messages only for unrecoverable errors
- Registry failures are logged but do not stop execution

## Windows-Specific Implementation

### String Conversion
- **Rust -> Windows API**: `OsString::encode_wide()` for UTF-16 encoding
- **Windows API -> Rust**: `to_string_lossy()` for safe conversion back
- Always ensure proper null termination for C-style strings

### Windows API Integration
- Check all Windows API return values with descriptive error messages
- Apply RAII patterns to all Windows resources (handles, registry keys, etc.)
- Use `unsafe` blocks sparingly with proper validation
- Use `mockall` for testing Windows API calls without system side-effects

## Testing

- **Naming**: `test_*.rs` files in `cssh-rs-core/src/tests/`, descriptive test function names
- **Pattern**: Arrange-Act-Assert for all tests, with a blank line between
  the three phases
- **Mocking**: Use `mockall` for all Windows API interactions - tests must have zero side-effects on the system
- **No external state**: tests must not modify registry, filesystem, or process state

## Commit conventions

Use the `/workflows:commit` skill to draft messages. Repo specifics:

- **Subject**: imperative mood, first word capitalized; optional lowercase
  `scope:` prefix mirroring the scopes already in `git log` (e.g. `client:`,
  `control mode:`) - do not invent new ones. No trailing period; keep under
  ~72 characters.
- Do NOT pre-append a PR number in parentheses (`(#123)`) - GitHub's
  squash-merge adds it automatically when the PR lands.
- **Issue/PR references**: one per line in the footer, never in the
  subject or body prose. A commit that resolves an issue ends with a
  `Closes: #<number>` trailer, so the issue closes when the commit lands
  on `main`; every other reference is a `GitHub: #<number>` trailer. Do
  not use `Fixes:`.
- **AI co-authorship (MANDATORY for AI-generated commits)**: include exactly
  one `Co-authored-by: <Model Name> <noreply@anthropic.com>` trailer (e.g.
  `Co-authored-by: Claude Opus 4.6 <noreply@anthropic.com>`), using the
  git-canonical casing `Co-authored-by:`.

## User Interaction

- Clarify open questions before starting work
- Identify and resolve all ambiguities and assumptions up front
- Evaluate trade-offs before choosing an approach

## Pull requests

Use the `/workflows:github-pr` skill for both creating PRs and addressing
review feedback. Repo specifics:

- Create PRs from the commit with `gh pr create --fill`; add
  `--label no-news-fragment-needed` when the change has no user-facing
  effect.
- **The PR title and body ARE the commit message.** `--fill` copies the
  commit subject into the title and the commit body into the description;
  they must stay byte-for-byte identical to it and meet the same
  `## Commit conventions` bar. Do NOT hand-edit the PR to add an intro, a
  stacking note, a `> [!WARNING]`, a summary of the diff, or a
  generated-by footer - none of that is in the commit message. Anything
  worth saying on the PR belongs in the commit message (subject, body,
  trailers) so both carry it. If the PR text drifts from the commit, fix
  the commit and re-run `--fill`; never patch the PR description on its own.
- **News fragments**: user-facing changes need a fragment at
  `news/<name>.<type>.md`, where `<type>` is one of `feature`, `bugfix`,
  `security`, `deprecation`, or `removal`. This is enforced by
  `.github/workflows/news-fragment-check.yml` and can be waived with the
  `no-news-fragment-needed` label.
- When addressing feedback: reply to every unresolved review thread, resolve
  each one only after its fix is pushed, and push to update the PR.

## Completion Checklist

Before considering any task complete, first self-review your changes by
running `/workflows:scrutinize` on them. Then confirm:

1. Documentation is complete and accurate
2. All tests pass (`cargo doc-tests && cargo test`)
3. Code is formatted (`cargo fmt`)
4. No clippy warnings (`cargo lint`)
5. No forbidden Unicode (`cargo xtask check-typography`)
6. No new comments, baseline current (`cargo xtask check-comments`)
7. All interactions with external systems are mocked in tests
8. Configuration changes maintain backwards compatibility

//! Comment ratchet that fails when a tracked source file holds more code comments than its baseline allows.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use toml_edit::{value, DocumentMut, Item, Table};

/// Repository-relative path of the per-file comment baseline.
pub const BASELINE_PATH: &str = "xtask/comment-baseline.toml";

/// Comment bodies that start with one of these prefixes do not count:
/// `SAFETY:` justifies an `unsafe` block, the rest configure a tool.
const EXEMPT_PREFIXES: &[&str] = &[
    "SAFETY:",
    "noqa",
    "type:",
    "pyright:",
    "pyrefly:",
    "pragma:",
    "fmt:",
    "ruff:",
    "mypy:",
    "pylint:",
    "shellcheck ",
    "yaml-language-server:",
    "eslint-",
    "@ts-",
    "-*-",
];

/// All side-effecting operations performed by the comment ratchet.
pub trait CommentsSystem {
    /// Return the repository-relative paths reported by `git ls-files`.
    ///
    /// # Returns
    /// Forward-slash paths of every tracked file.
    ///
    /// # Errors
    /// Returns an error if `git` cannot be started or exits non-zero.
    fn list_tracked_files(&self) -> Result<Vec<String>>;

    /// Return whether a file exists at the repository-relative `path`.
    ///
    /// # Arguments
    /// * `path` - Repository-relative path to test.
    ///
    /// # Returns
    /// `true` when the file exists.
    fn path_exists(&self, path: &Path) -> bool;

    /// Read the file at the repository-relative `path` as raw bytes.
    ///
    /// # Arguments
    /// * `path` - Repository-relative path to read.
    ///
    /// # Returns
    /// The file's contents.
    ///
    /// # Errors
    /// Returns an error if the file cannot be read.
    fn read_file(&self, path: &Path) -> Result<Vec<u8>>;

    /// Write `contents` to the repository-relative `path`, replacing it.
    ///
    /// # Arguments
    /// * `path` - Repository-relative path to write.
    /// * `contents` - New file contents.
    ///
    /// # Errors
    /// Returns an error if the file cannot be written.
    fn write_file(&self, path: &Path, contents: &str) -> Result<()>;
}

/// Production implementation of [`CommentsSystem`], rooted at the git top-level directory.
pub struct RealSystem {
    root: PathBuf,
}

#[cfg_attr(coverage_nightly, coverage(off))]
impl RealSystem {
    /// Return a system rooted at the top level of the current git checkout.
    ///
    /// # Returns
    /// The system, so that paths resolve the same from any subdirectory.
    ///
    /// # Errors
    /// Returns an error if `git rev-parse --show-toplevel` fails.
    pub fn new() -> Result<Self> {
        let output = std::process::Command::new("git")
            .args(["rev-parse", "--show-toplevel"])
            .output()
            .context("failed to run `git rev-parse --show-toplevel`")?;
        if !output.status.success() {
            bail!(
                "`git rev-parse --show-toplevel` exited non-zero: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        let root = String::from_utf8(output.stdout)
            .context("`git rev-parse --show-toplevel` produced non-UTF-8 output")?;
        Ok(Self {
            root: PathBuf::from(root.trim()),
        })
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
impl CommentsSystem for RealSystem {
    fn list_tracked_files(&self) -> Result<Vec<String>> {
        let output = std::process::Command::new("git")
            .args(["ls-files"])
            .current_dir(&self.root)
            .output()
            .context("failed to run `git ls-files`")?;
        if !output.status.success() {
            bail!(
                "`git ls-files` exited non-zero: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        let stdout =
            String::from_utf8(output.stdout).context("`git ls-files` produced non-UTF-8 output")?;
        Ok(stdout
            .lines()
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect())
    }

    fn path_exists(&self, path: &Path) -> bool {
        self.root.join(path).is_file()
    }

    fn read_file(&self, path: &Path) -> Result<Vec<u8>> {
        let full = self.root.join(path);
        std::fs::read(&full).with_context(|| format!("failed to read {}", full.display()))
    }

    fn write_file(&self, path: &Path, contents: &str) -> Result<()> {
        let full = self.root.join(path);
        std::fs::write(&full, contents)
            .with_context(|| format!("failed to write {}", full.display()))
    }
}

/// Comment syntax of a scanned file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Syntax {
    /// `//` and `/* */`, except the `///`, `//!`, `/** */` and `/*! */` doc comments.
    Rust,
    /// `//` and `/* */`, except `/** */` JSDoc.
    JavaScript,
    /// `#` outside strings.
    Python,
    /// `#` that starts a word, outside quotes and heredocs.
    Shell,
    /// YAML `#`, plus shell comments in `run:` and JavaScript comments in `script:` block scalars.
    Yaml,
    /// `#` outside strings.
    Toml,
    /// A Robot Framework cell that starts with `#`.
    Robot,
    /// `rem` and `::` lines.
    Batch,
    /// A line that starts with `#`, as in `.gitignore`.
    HashLine,
}

/// A line that holds a counted comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    /// 1-based line number.
    pub line: u32,
    /// The comment's text on that line, markers included, trimmed.
    pub text: String,
}

/// Counted comment lines per repository-relative path.
pub type Counts = BTreeMap<String, usize>;

/// Return the comment syntax of `path`, or `None` when the ratchet ignores the file.
///
/// # Arguments
/// * `path` - Forward-slash path as emitted by `git ls-files`.
///
/// # Returns
/// The file's [`Syntax`], or `None` for files that are not scanned.
pub fn syntax_for(path: &str) -> Option<Syntax> {
    let name = path.rsplit('/').next().unwrap_or(path);
    if name == ".gitignore" || name == ".gitattributes" {
        return Some(Syntax::HashLine);
    }
    if path.starts_with(".githooks/") && !name.contains('.') {
        return Some(Syntax::Shell);
    }
    let (_, ext) = name.rsplit_once('.')?;
    match ext.to_ascii_lowercase().as_str() {
        "rs" => Some(Syntax::Rust),
        "js" | "mjs" => Some(Syntax::JavaScript),
        "py" => Some(Syntax::Python),
        "sh" => Some(Syntax::Shell),
        "yml" | "yaml" => Some(Syntax::Yaml),
        "toml" => Some(Syntax::Toml),
        "robot" | "resource" => Some(Syntax::Robot),
        "bat" | "cmd" => Some(Syntax::Batch),
        _ => None,
    }
}

/// Return every line of `source` that holds a counted comment.
///
/// # Arguments
/// * `syntax` - Comment syntax to apply.
/// * `source` - File contents.
///
/// # Returns
/// One [`Comment`] per line, in line order. Doc comments, `SAFETY:`
/// justifications, tool directives and shebangs are left out.
pub fn find_comments(syntax: Syntax, source: &str) -> Vec<Comment> {
    let mut out = Collector::default();
    match syntax {
        Syntax::Rust => scan_c_like(source, true, &mut out),
        Syntax::JavaScript => scan_c_like(source, false, &mut out),
        Syntax::Python => scan_hash_comments(source, true, &mut out),
        Syntax::Shell => scan_shell(source, &mut out),
        Syntax::Yaml => scan_yaml(source, &mut out),
        Syntax::Toml => scan_hash_comments(source, false, &mut out),
        Syntax::Robot => scan_robot(source, &mut out),
        Syntax::Batch => scan_batch(source, &mut out),
        Syntax::HashLine => scan_hash_lines(source, &mut out),
    }
    out.finish()
}

#[derive(Default)]
struct Collector {
    offset: u32,
    lines: BTreeMap<u32, String>,
}

impl Collector {
    fn add(&mut self, line: u32, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        self.lines
            .entry(self.offset + line)
            .or_insert_with(|| text.to_owned());
    }

    fn add_chars(&mut self, line: u32, chars: &[char]) {
        self.add(line, &chars.iter().collect::<String>());
    }

    fn finish(self) -> Vec<Comment> {
        self.lines
            .into_iter()
            .map(|(line, text)| Comment { line, text })
            .collect()
    }
}

fn is_exempt(body: &str) -> bool {
    let body = body.trim_start();
    EXEMPT_PREFIXES
        .iter()
        .any(|prefix| body.starts_with(prefix))
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn end_of_line(chars: &[char], from: usize) -> usize {
    chars[from..]
        .iter()
        .position(|&c| c == '\n')
        .map_or(chars.len(), |p| from + p)
}

/// Skip a literal opened by `width` quote characters at `start` and return the index after its closing quotes.
fn skip_string(chars: &[char], start: usize, width: usize, escapes: bool, line: &mut u32) -> usize {
    let quote = chars[start];
    let mut i = start + width;
    while i < chars.len() {
        match chars[i] {
            '\\' if escapes => {
                if chars.get(i + 1) == Some(&'\n') {
                    *line += 1;
                }
                i += 2;
            }
            '\n' => {
                *line += 1;
                i += 1;
            }
            _ if chars
                .get(i..i + width)
                .is_some_and(|run| run.iter().all(|&c| c == quote)) =>
            {
                return i + width;
            }
            _ => i += 1,
        }
    }
    chars.len()
}

/// Return the index after a Rust raw string literal starting at `i`, or `None` if there is none.
fn skip_rust_raw_string(chars: &[char], i: usize, line: &mut u32) -> Option<usize> {
    let mut j = i;
    if matches!(chars.get(j), Some('b' | 'c')) {
        j += 1;
    }
    if chars.get(j) != Some(&'r') {
        return None;
    }
    j += 1;
    let hashes = chars[j..].iter().take_while(|&&c| c == '#').count();
    j += hashes;
    if chars.get(j) != Some(&'"') {
        return None;
    }
    j += 1;
    while j < chars.len() {
        if chars[j] == '\n' {
            *line += 1;
        } else if chars[j] == '"'
            && chars[j + 1..].iter().take_while(|&&c| c == '#').count() >= hashes
        {
            return Some(j + 1 + hashes);
        }
        j += 1;
    }
    Some(chars.len())
}

/// Return the index after a Rust char literal at `i`, or `None` for a lifetime or label.
fn skip_rust_char(chars: &[char], i: usize) -> Option<usize> {
    if chars.get(i + 1) == Some(&'\\') {
        let mut j = i + 3;
        while j < chars.len() && chars[j] != '\'' && chars[j] != '\n' {
            j += 1;
        }
        return Some(j + 1);
    }
    (chars.get(i + 2) == Some(&'\'')).then_some(i + 3)
}

/// Return the index after a JavaScript regex literal at `i`, or `None` if `/` is not one.
fn skip_js_regex(chars: &[char], i: usize) -> Option<usize> {
    let mut j = i + 1;
    let mut in_class = false;
    while j < chars.len() {
        match chars[j] {
            '\\' => j += 2,
            '\n' => return None,
            '[' => {
                in_class = true;
                j += 1;
            }
            ']' => {
                in_class = false;
                j += 1;
            }
            '/' if !in_class => return Some(j + 1),
            _ => j += 1,
        }
    }
    None
}

fn scan_c_like(source: &str, rust: bool, out: &mut Collector) {
    let chars: Vec<char> = source.chars().collect();
    let at = |k: usize| chars.get(k).copied().unwrap_or('\0');
    let mut line = 1;
    let mut i = 0;
    let mut last_significant = '\0';
    let mut exempt_through: Option<u32> = None;
    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            line += 1;
            i += 1;
            continue;
        }
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '/' && at(i + 1) == '/' {
            let end = end_of_line(&chars, i);
            let body: String = chars[i + 2..end].iter().collect();
            let doc = rust
                && (body.starts_with('!') || (body.starts_with('/') && !body.starts_with("//")));
            let own_line = chars[..i]
                .iter()
                .rev()
                .take_while(|&&c| c != '\n')
                .all(|c| c.is_whitespace());
            let safety = body.trim_start().starts_with("SAFETY:")
                || (own_line && exempt_through == Some(line - 1));
            exempt_through = (own_line && safety && !doc).then_some(line);
            if !doc && !safety && !is_exempt(&body) {
                out.add_chars(line, &chars[i..end]);
            }
            i = end;
            continue;
        }
        if c == '/' && at(i + 1) == '*' {
            let doc = (rust && at(i + 2) == '!')
                || (at(i + 2) == '*' && at(i + 3) != '*' && at(i + 3) != '/');
            let mut depth = 0;
            let mut j = i;
            let mut segment = i;
            let mut lines = Vec::new();
            while j < chars.len() {
                if chars[j] == '/' && at(j + 1) == '*' && (rust || depth == 0) {
                    depth += 1;
                    j += 2;
                } else if chars[j] == '*' && at(j + 1) == '/' {
                    depth -= 1;
                    j += 2;
                    if depth == 0 {
                        break;
                    }
                } else if chars[j] == '\n' {
                    lines.push((line, segment, j));
                    line += 1;
                    j += 1;
                    segment = j;
                } else {
                    j += 1;
                }
            }
            lines.push((line, segment, j.min(chars.len())));
            let body: String = chars[i + 2..j.min(chars.len())].iter().collect();
            if !doc && !is_exempt(&body) {
                for (n, from, to) in lines {
                    out.add_chars(n, &chars[from..to]);
                }
            }
            i = j;
            continue;
        }
        if c == '"' {
            i = skip_string(&chars, i, 1, true, &mut line);
            last_significant = '"';
            continue;
        }
        if rust {
            if c == '\'' {
                if let Some(next) = skip_rust_char(&chars, i) {
                    i = next;
                    continue;
                }
            } else if matches!(c, 'r' | 'b' | 'c') && (i == 0 || !is_ident(chars[i - 1])) {
                if let Some(next) = skip_rust_raw_string(&chars, i, &mut line) {
                    i = next;
                    continue;
                }
            }
        } else if c == '\'' || c == '`' {
            i = skip_string(&chars, i, 1, true, &mut line);
            last_significant = c;
            continue;
        } else if c == '/' && "\0(,=:[!&|?{};+-*%<>~^".contains(last_significant) {
            if let Some(next) = skip_js_regex(&chars, i) {
                i = next;
                last_significant = '/';
                continue;
            }
        }
        last_significant = c;
        i += 1;
    }
}

/// Collect `#` comments outside single- and triple-quoted strings, as in Python and TOML.
fn scan_hash_comments(source: &str, single_quote_escapes: bool, out: &mut Collector) {
    let chars: Vec<char> = source.chars().collect();
    let mut line = 1;
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\n' => {
                line += 1;
                i += 1;
            }
            '#' => {
                let end = end_of_line(&chars, i);
                let body: String = chars[i + 1..end].iter().collect();
                let shebang = i == 0 && body.starts_with('!');
                if !shebang && !is_exempt(&body) {
                    out.add_chars(line, &chars[i..end]);
                }
                i = end;
            }
            quote @ ('"' | '\'') => {
                let width = if chars.get(i..i + 3) == Some(&[quote; 3][..]) {
                    3
                } else {
                    1
                };
                let escapes = quote == '"' || single_quote_escapes;
                i = skip_string(&chars, i, width, escapes, &mut line);
            }
            _ => i += 1,
        }
    }
}

/// Return the heredoc delimiter introduced by `<<` at `i`, and the index after it.
fn parse_heredoc(chars: &[char], i: usize) -> Option<(String, usize)> {
    let mut j = i + 2;
    if chars.get(j) == Some(&'<') {
        return None;
    }
    if chars.get(j) == Some(&'-') {
        j += 1;
    }
    while chars.get(j) == Some(&' ') {
        j += 1;
    }
    let quote = chars.get(j).copied().filter(|c| *c == '\'' || *c == '"');
    if quote.is_some() {
        j += 1;
    }
    let start = j;
    while j < chars.len() && (is_ident(chars[j]) || chars[j] == '-') {
        j += 1;
    }
    if j == start {
        return None;
    }
    let delimiter: String = chars[start..j].iter().collect();
    if quote.is_some() && chars.get(j) == quote.as_ref() {
        j += 1;
    }
    Some((delimiter, j))
}

fn scan_shell(source: &str, out: &mut Collector) {
    let chars: Vec<char> = source.chars().collect();
    let mut line = 1;
    let mut i = 0;
    let mut heredocs: Vec<String> = Vec::new();
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\n' => {
                line += 1;
                i += 1;
                for delimiter in std::mem::take(&mut heredocs) {
                    while i < chars.len() {
                        let end = end_of_line(&chars, i);
                        let body: String = chars[i..end].iter().collect();
                        i = (end + 1).min(chars.len());
                        line += 1;
                        if body.trim() == delimiter {
                            break;
                        }
                    }
                }
            }
            '#' if i == 0 || chars[i - 1].is_whitespace() || ";|&(".contains(chars[i - 1]) => {
                let end = end_of_line(&chars, i);
                let body: String = chars[i + 1..end].iter().collect();
                let shebang = i == 0 && body.starts_with('!');
                if !shebang && !is_exempt(&body) {
                    out.add_chars(line, &chars[i..end]);
                }
                i = end;
            }
            '\'' => i = skip_string(&chars, i, 1, false, &mut line),
            '"' => i = skip_string(&chars, i, 1, true, &mut line),
            '\\' => {
                if chars.get(i + 1) == Some(&'\n') {
                    line += 1;
                }
                i += 2;
            }
            '<' if chars.get(i + 1) == Some(&'<') => match parse_heredoc(&chars, i) {
                Some((delimiter, next)) => {
                    heredocs.push(delimiter);
                    i = next;
                }
                None => i += 3,
            },
            _ => i += 1,
        }
    }
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// Return the byte offset where a YAML comment starts on `line`, if any.
fn yaml_comment_start(line: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    let mut prev = ' ';
    let mut prev_significant = ':';
    let mut chars = line.char_indices().peekable();
    while let Some((pos, c)) = chars.next() {
        match quote {
            Some('\'') if c == '\'' => {
                if chars.peek().map(|&(_, n)| n) == Some('\'') {
                    chars.next();
                } else {
                    quote = None;
                }
            }
            Some('"') if c == '\\' => {
                chars.next();
            }
            Some('"') if c == '"' => quote = None,
            Some(_) => {}
            None => {
                if c == '#' && prev.is_whitespace() {
                    return Some(pos);
                }
                if (c == '\'' || c == '"')
                    && prev.is_whitespace()
                    && ":-[{,?".contains(prev_significant)
                {
                    quote = Some(c);
                }
                if !c.is_whitespace() {
                    prev_significant = c;
                }
            }
        }
        prev = c;
    }
    None
}

/// Return the key column and embedded syntax of a block scalar that `content` opens, if any.
fn yaml_block_scalar(content: &str) -> Option<(usize, Option<Syntax>)> {
    let (head, indicator) = content.rsplit_once(':')?;
    let indicator = indicator.trim();
    let mut rest = indicator.chars();
    if !matches!(rest.next(), Some('|' | '>')) || !rest.all(|c| matches!(c, '-' | '+' | '0'..='9'))
    {
        return None;
    }
    let trimmed = head.trim_start();
    let (column, key) = match trimmed.strip_prefix("- ") {
        Some(key) => (indent_of(head) + 2, key.trim()),
        None => (indent_of(head), trimmed.trim()),
    };
    let embedded = match key.trim_matches(|c| c == '"' || c == '\'') {
        "run" => Some(Syntax::Shell),
        "script" => Some(Syntax::JavaScript),
        _ => None,
    };
    Some((column, embedded))
}

fn scan_yaml(source: &str, out: &mut Collector) {
    let lines: Vec<&str> = source.split('\n').collect();
    let mut idx = 0;
    while idx < lines.len() {
        let text = lines[idx].trim_end_matches('\r');
        let comment = yaml_comment_start(text);
        if let Some(pos) = comment {
            let body = &text[pos + 1..];
            if !is_exempt(body) {
                out.add(idx as u32 + 1, &text[pos..]);
            }
        }
        idx += 1;
        let content = comment.map_or(text, |pos| &text[..pos]).trim_end();
        let Some((column, embedded)) = yaml_block_scalar(content) else {
            continue;
        };
        let start = idx;
        while idx < lines.len() {
            let next = lines[idx].trim_end_matches('\r');
            if next.trim().is_empty() || indent_of(next) > column {
                idx += 1;
            } else {
                break;
            }
        }
        if let Some(syntax) = embedded {
            let block = lines[start..idx].join("\n");
            let mut inner = Collector {
                offset: out.offset + start as u32,
                ..Collector::default()
            };
            match syntax {
                Syntax::JavaScript => scan_c_like(&block, false, &mut inner),
                _ => scan_shell(&block, &mut inner),
            }
            out.lines.extend(inner.lines);
        }
    }
}

fn scan_robot(source: &str, out: &mut Collector) {
    let mut in_comments_section = false;
    for (idx, raw) in source.split('\n').enumerate() {
        let text = raw.trim_end_matches('\r');
        let line = idx as u32 + 1;
        let trimmed = text.trim_start();
        if trimmed.starts_with('*') {
            in_comments_section = trimmed
                .trim_matches(|c: char| c == '*' || c.is_whitespace())
                .eq_ignore_ascii_case("comments");
            continue;
        }
        if in_comments_section || trimmed.starts_with('#') {
            out.add(line, trimmed);
            continue;
        }
        let bytes = text.as_bytes();
        let cell_comment = (1..bytes.len()).find(|&pos| {
            bytes[pos] == b'#'
                && (bytes[pos - 1] == b'\t' || (pos >= 2 && &bytes[pos - 2..pos] == b"  "))
        });
        if let Some(pos) = cell_comment {
            out.add(line, &text[pos..]);
        }
    }
}

fn scan_batch(source: &str, out: &mut Collector) {
    for (idx, raw) in source.split('\n').enumerate() {
        let trimmed = raw.trim();
        let lower = trimmed.trim_start_matches('@').to_ascii_lowercase();
        let rem = lower == "rem"
            || (lower.starts_with("rem") && lower[3..].starts_with(char::is_whitespace));
        if rem || trimmed.starts_with("::") {
            out.add(idx as u32 + 1, trimmed);
        }
    }
}

fn scan_hash_lines(source: &str, out: &mut Collector) {
    for (idx, raw) in source.split('\n').enumerate() {
        let trimmed = raw.trim();
        if trimmed.starts_with('#') {
            out.add(idx as u32 + 1, trimmed);
        }
    }
}

/// Return the counted comments of every scanned tracked file that has any.
///
/// # Arguments
/// * `system` - Injected I/O provider.
///
/// # Returns
/// Comments keyed by repository-relative path. Files that are not
/// valid UTF-8 are skipped with a warning.
///
/// # Errors
/// Returns an error when listing or reading a file fails.
pub fn scan_repository<S: CommentsSystem>(system: &S) -> Result<BTreeMap<String, Vec<Comment>>> {
    let mut found = BTreeMap::new();
    for path in system.list_tracked_files()? {
        let Some(syntax) = syntax_for(&path) else {
            continue;
        };
        let bytes = system.read_file(Path::new(&path))?;
        let Ok(source) = String::from_utf8(bytes) else {
            log::warn!("skipping {path}: not valid UTF-8");
            continue;
        };
        let comments = find_comments(syntax, &source);
        if !comments.is_empty() {
            found.insert(path, comments);
        }
    }
    Ok(found)
}

/// Parse the baseline file's contents.
///
/// # Arguments
/// * `text` - Contents of [`BASELINE_PATH`].
///
/// # Returns
/// The allowed comment-line count per path.
///
/// # Errors
/// Returns an error when the text is not TOML or a count is not a non-negative integer.
pub fn parse_baseline(text: &str) -> Result<Counts> {
    let doc: DocumentMut = text
        .parse()
        .with_context(|| format!("failed to parse {BASELINE_PATH}"))?;
    let mut counts = Counts::new();
    let Some(files) = doc.get("files") else {
        return Ok(counts);
    };
    let table = files
        .as_table()
        .with_context(|| format!("`files` in {BASELINE_PATH} must be a table"))?;
    for (path, item) in table {
        let count = item
            .as_integer()
            .and_then(|n| usize::try_from(n).ok())
            .with_context(|| {
                format!("`files.\"{path}\"` in {BASELINE_PATH} must be a non-negative integer")
            })?;
        counts.insert(path.to_owned(), count);
    }
    Ok(counts)
}

/// Render `counts` as the baseline file's contents.
///
/// # Arguments
/// * `counts` - Comment-line count per path; zero counts are left out.
///
/// # Returns
/// TOML text with one `files` entry per path, sorted by path.
pub fn render_baseline(counts: &Counts) -> String {
    let mut table = Table::new();
    for (path, &count) in counts {
        if count > 0 {
            table.insert(path, value(i64::try_from(count).unwrap_or(i64::MAX)));
        }
    }
    let mut doc = DocumentMut::new();
    doc.insert("files", Item::Table(table));
    doc.to_string()
}

fn read_baseline<S: CommentsSystem>(system: &S) -> Result<Option<Counts>> {
    let path = Path::new(BASELINE_PATH);
    if !system.path_exists(path) {
        return Ok(None);
    }
    let bytes = system.read_file(path)?;
    let text = String::from_utf8(bytes).with_context(|| format!("{BASELINE_PATH} is not UTF-8"))?;
    parse_baseline(&text).map(Some)
}

fn over_budget<'a>(
    found: &'a BTreeMap<String, Vec<Comment>>,
    baseline: &Counts,
) -> Vec<(&'a str, usize, &'a [Comment])> {
    found
        .iter()
        .filter_map(|(path, comments)| {
            let allowed = baseline.get(path).copied().unwrap_or(0);
            (comments.len() > allowed).then_some((path.as_str(), allowed, comments.as_slice()))
        })
        .collect()
}

fn list_over_budget(over: &[(&str, usize, &[Comment])]) -> String {
    over.iter()
        .map(|(path, allowed, comments)| {
            let listing: String = comments
                .iter()
                .map(|c| format!("\n  {path}:{}: {}", c.line, c.text))
                .collect();
            format!(
                "{path}: {} comment line(s), baseline allows {allowed}:{listing}",
                comments.len()
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Return every counted comment in the repository as `path:line: text` lines.
///
/// # Arguments
/// * `system` - Injected I/O provider.
///
/// # Returns
/// One line per counted comment line, sorted by path and line, each ending in a newline.
///
/// # Errors
/// Returns an error when listing or reading a file fails.
pub fn list_comments<S: CommentsSystem>(system: &S) -> Result<String> {
    let found = scan_repository(system)?;
    Ok(found
        .iter()
        .flat_map(|(path, comments)| {
            comments
                .iter()
                .map(move |c| format!("{path}:{}: {}\n", c.line, c.text))
        })
        .collect())
}

/// Fail when a scanned file holds more comment lines than the baseline allows, or fewer than it records.
///
/// # Arguments
/// * `system` - Injected I/O provider.
///
/// # Returns
/// `Ok(())` when every file's comment-line count equals its baseline entry.
///
/// # Errors
/// Returns an error when a file exceeds its baseline, when the baseline
/// records more comments than remain, or when an I/O operation fails.
pub fn check_comments<S: CommentsSystem>(system: &S) -> Result<()> {
    let found = scan_repository(system)?;
    let baseline = read_baseline(system)?.unwrap_or_default();

    let over = over_budget(&found, &baseline);
    if !over.is_empty() {
        log::error!(
            "check-comments: comments are banned; delete the new ones.\n\
             See the `Comments` section of AGENTS.md for what to do with a\n\
             comment whose information must survive.\n\
             \n\
             {}",
            list_over_budget(&over)
        );
        bail!("{} file(s) exceed the comment baseline", over.len());
    }

    let stale: Vec<String> = baseline
        .iter()
        .filter_map(|(path, &allowed)| {
            let actual = found.get(path).map_or(0, Vec::len);
            (actual < allowed)
                .then(|| format!("{path}: baseline allows {allowed}, {actual} remain"))
        })
        .collect();
    if !stale.is_empty() {
        log::error!(
            "check-comments: the baseline records comments that are gone.\n\
             Run `cargo xtask check-comments --update-baseline` to lock in the deletions.\n\
             \n\
             {}",
            stale.join("\n")
        );
        bail!("{BASELINE_PATH} is stale for {} file(s)", stale.len());
    }

    let total: usize = found.values().map(Vec::len).sum();
    log::info!(
        "check-comments: {total} comment line(s) left in {} file(s), none above the baseline.",
        found.len()
    );
    Ok(())
}

/// Rewrite the baseline to the current comment-line counts, refusing to raise any count.
///
/// Creates the baseline from scratch when none exists.
///
/// # Arguments
/// * `system` - Injected I/O provider.
///
/// # Returns
/// `Ok(())` once the baseline is written.
///
/// # Errors
/// Returns an error when a file holds more comment lines than the
/// existing baseline allows, or when an I/O operation fails.
pub fn update_comment_baseline<S: CommentsSystem>(system: &S) -> Result<()> {
    let found = scan_repository(system)?;
    if let Some(baseline) = read_baseline(system)? {
        let over = over_budget(&found, &baseline);
        if !over.is_empty() {
            log::error!(
                "check-comments: refusing to raise the baseline; delete the new comments.\n\
                 \n\
                 {}",
                list_over_budget(&over)
            );
            bail!("{} file(s) exceed the comment baseline", over.len());
        }
    }
    let counts: Counts = found
        .iter()
        .map(|(path, comments)| (path.clone(), comments.len()))
        .collect();
    system.write_file(Path::new(BASELINE_PATH), &render_baseline(&counts))?;
    let total: usize = counts.values().sum();
    log::info!(
        "check-comments: wrote {BASELINE_PATH} with {total} comment line(s) in {} file(s).",
        counts.len()
    );
    Ok(())
}

#[cfg(test)]
#[path = "tests/test_comments.rs"]
mod tests;

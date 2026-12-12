//! Tests for the comments module.

use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use mockall::mock;

use crate::comments::{
    check_comments, find_comments, list_comments, parse_baseline, render_baseline, syntax_for,
    update_comment_baseline, Comment, CommentsSystem, Counts, Syntax, BASELINE_PATH,
};

mock! {
    CommentsSystemMock {}
    impl CommentsSystem for CommentsSystemMock {
        fn list_tracked_files(&self) -> Result<Vec<String>>;
        fn path_exists(&self, path: &Path) -> bool;
        fn read_file(&self, path: &Path) -> Result<Vec<u8>>;
        fn write_file(&self, path: &Path, contents: &str) -> Result<()>;
    }
}

fn lines(syntax: Syntax, source: &str) -> Vec<u32> {
    find_comments(syntax, source)
        .into_iter()
        .map(|c| c.line)
        .collect()
}

fn texts(syntax: Syntax, source: &str) -> Vec<String> {
    find_comments(syntax, source)
        .into_iter()
        .map(|c| c.text)
        .collect()
}

fn repo(
    files: &[(&'static str, &'static str)],
    baseline: Option<&'static str>,
) -> MockCommentsSystemMock {
    let mut system = MockCommentsSystemMock::new();
    let tracked: Vec<String> = files.iter().map(|(p, _)| (*p).to_owned()).collect();
    system
        .expect_list_tracked_files()
        .returning(move || Ok(tracked.clone()));
    system
        .expect_path_exists()
        .returning(move |path| path == Path::new(BASELINE_PATH) && baseline.is_some());
    let contents: Vec<(&'static str, &'static str)> = files.to_vec();
    system.expect_read_file().returning(move |path| {
        if path == Path::new(BASELINE_PATH) {
            return Ok(baseline.unwrap_or_default().as_bytes().to_vec());
        }
        let (_, text) = contents
            .iter()
            .find(|(p, _)| Path::new(p) == path)
            .expect("unexpected read");
        Ok(text.as_bytes().to_vec())
    });
    system
}

fn counts(entries: &[(&str, usize)]) -> Counts {
    entries
        .iter()
        .map(|(path, count)| ((*path).to_owned(), *count))
        .collect()
}

#[test]
fn test_syntax_for_maps_source_extensions() {
    assert_eq!(syntax_for("cssh-rs-core/src/lib.rs"), Some(Syntax::Rust));
    assert_eq!(
        syntax_for("xtask/social-preview/generate.mjs"),
        Some(Syntax::JavaScript)
    );
    assert_eq!(syntax_for("automation/x.py"), Some(Syntax::Python));
    assert_eq!(syntax_for("scripts/run.sh"), Some(Syntax::Shell));
    assert_eq!(syntax_for(".github/workflows/ci.yml"), Some(Syntax::Yaml));
    assert_eq!(syntax_for("a.yaml"), Some(Syntax::Yaml));
    assert_eq!(syntax_for("Cargo.toml"), Some(Syntax::Toml));
    assert_eq!(syntax_for("tests/e2e/suites/a.robot"), Some(Syntax::Robot));
    assert_eq!(
        syntax_for("tests/e2e/resources/a.resource"),
        Some(Syntax::Robot)
    );
    assert_eq!(syntax_for("xtask/src/vm/install.bat"), Some(Syntax::Batch));
}

#[test]
fn test_syntax_for_handles_dotfiles_and_hooks() {
    assert_eq!(syntax_for(".gitignore"), Some(Syntax::HashLine));
    assert_eq!(syntax_for("demo/.gitignore"), Some(Syntax::HashLine));
    assert_eq!(syntax_for(".gitattributes"), Some(Syntax::HashLine));
    assert_eq!(syntax_for(".githooks/pre-commit"), Some(Syntax::Shell));
}

#[test]
fn test_syntax_for_ignores_other_files() {
    assert_eq!(syntax_for("README.md"), None);
    assert_eq!(syntax_for("templates/social-preview.html"), None);
    assert_eq!(syntax_for("Cargo.lock"), None);
    assert_eq!(syntax_for("LICENSE"), None);
    assert_eq!(syntax_for(".githooks/README.md"), None);
}

#[test]
fn test_rust_counts_line_and_trailing_comments() {
    let source = "// lead\nfn main() {\n    run(); // trailing\n}\n";

    let found = find_comments(Syntax::Rust, source);

    assert_eq!(
        found,
        vec![
            Comment {
                line: 1,
                text: "// lead".to_owned()
            },
            Comment {
                line: 3,
                text: "// trailing".to_owned()
            },
        ]
    );
}

#[test]
fn test_rust_skips_doc_comments() {
    let source = "//! module\n/// item\n/** block doc */\n/*! inner doc */\nfn f() {}\n";

    assert!(find_comments(Syntax::Rust, source).is_empty());
}

#[test]
fn test_rust_counts_quadruple_slash_and_empty_block() {
    let source = "//// not a doc\n/**/\n/*** banner ***/\n";

    assert_eq!(lines(Syntax::Rust, source), vec![1, 2, 3]);
}

#[test]
fn test_rust_counts_every_line_of_a_nested_block_comment() {
    let source = "/* outer\n/* inner */\nstill outer */\nfn f() {}\n";

    assert_eq!(lines(Syntax::Rust, source), vec![1, 2, 3]);
}

#[test]
fn test_rust_ignores_slashes_inside_literals() {
    let source = concat!(
        "let a = \"http://x\";\n",
        "let b = r#\"// raw \"# ;\n",
        "let c = b\"/* bytes */\";\n",
        "let d = '\"'; // after char\n",
        "fn f<'a>(x: &'a str) -> &'a str { \"//\" }\n",
        "let e = '\\''; let g = \"\\\"//\";\n",
    );

    assert_eq!(lines(Syntax::Rust, source), vec![4]);
}

#[test]
fn test_rust_tracks_lines_through_multiline_strings() {
    let source = "let s = \"a\nb\nc\";\n// after\nlet r = r\"x\ny\"; // raw\n";

    assert_eq!(lines(Syntax::Rust, source), vec![4, 6]);
}

#[test]
fn test_rust_exempts_whole_safety_block() {
    let source = concat!(
        "// SAFETY: the handle is owned\n",
        "// by this wrapper for its lifetime.\n",
        "unsafe impl Send for X {}\n",
        "// unrelated\n",
    );

    assert_eq!(texts(Syntax::Rust, source), vec!["// unrelated"]);
}

#[test]
fn test_rust_safety_exemption_stops_at_a_gap() {
    let source = "// SAFETY: fine\n\n// counted\n";

    assert_eq!(lines(Syntax::Rust, source), vec![3]);
}

#[test]
fn test_rust_trailing_comment_does_not_continue_safety_block() {
    let source = "let x = 1; // SAFETY: inline\n// counted\n";

    assert_eq!(lines(Syntax::Rust, source), vec![2]);
}

#[test]
fn test_rust_counts_a_line_with_two_comments_once() {
    let source = "f(/* a */ 1); // b\n";

    assert_eq!(lines(Syntax::Rust, source), vec![1]);
}

#[test]
fn test_javascript_counts_comments_but_not_jsdoc() {
    let source = "/** Doc. */\n// line\nconst a = 1; /* block */\n";

    assert_eq!(lines(Syntax::JavaScript, source), vec![2, 3]);
}

#[test]
fn test_javascript_ignores_slashes_in_strings_templates_and_regexes() {
    let source = concat!(
        "const u = 'http://a';\n",
        "const t = `// ${x} /*`;\n",
        "const r = s.replace(/\\/\\//g, \"\"); // real\n",
        "const q = a / b / c; // division\n",
    );

    assert_eq!(lines(Syntax::JavaScript, source), vec![3, 4]);
}

#[test]
fn test_javascript_does_not_nest_block_comments() {
    let source = "/* a /* b */\nconst x = 1;\n";

    assert_eq!(lines(Syntax::JavaScript, source), vec![1]);
}

#[test]
fn test_javascript_exempts_tool_directives() {
    let source = "// eslint-disable-next-line\n// @ts-check\n// prose\n";

    assert_eq!(lines(Syntax::JavaScript, source), vec![3]);
}

#[test]
fn test_python_counts_hash_comments_outside_strings() {
    let source = concat!(
        "#!/usr/bin/env python3\n",
        "# lead\n",
        "x = '#not'  # trailing\n",
        "y = \"\"\"\n# in docstring\n\"\"\"\n",
        "z = f\"{a}#\"\n",
    );

    assert_eq!(lines(Syntax::Python, source), vec![2, 3]);
}

#[test]
fn test_python_exempts_directives() {
    let source = concat!(
        "f()  # type: ignore[arg-type]\n",
        "def g():  # noqa: N802 - mirrors a name\n",
        "    pass  # pyright: ignore\n",
        "    x = ctypes.WinDLL  # pyrefly: ignore[missing-attribute]\n",
        "# -*- coding: utf-8 -*-\n",
        "h()  # pragma: no cover\n",
    );

    assert!(find_comments(Syntax::Python, source).is_empty());
}

#[test]
fn test_python_shebang_only_exempt_on_first_line() {
    let source = "x = 1\n#!/not/a/shebang\n";

    assert_eq!(lines(Syntax::Python, source), vec![2]);
}

#[test]
fn test_shell_counts_comments_but_not_parameter_expansions() {
    let source = concat!(
        "#!/bin/bash\n",
        "# lead\n",
        "echo $# ${#arr[@]} a#b\n",
        "echo '# quoted' \"# quoted\" # trailing\n",
        "# shellcheck disable=SC1091\n",
    );

    assert_eq!(lines(Syntax::Shell, source), vec![2, 4]);
}

#[test]
fn test_shell_skips_heredoc_bodies() {
    let source = concat!(
        "cat > out << 'EOF'\n",
        "# heading\n",
        "  EOF\n",
        "# after\n",
        "cat <<-END\n",
        "# body\n",
        "END\n",
    );

    assert_eq!(lines(Syntax::Shell, source), vec![4]);
}

#[test]
fn test_shell_keeps_line_numbers_across_continuations() {
    let source = "cmd \\\n  --flag # note\n";

    assert_eq!(lines(Syntax::Shell, source), vec![2]);
}

#[test]
fn test_yaml_counts_comments_outside_quotes() {
    let source = concat!(
        "# lead\n",
        "name: CI # trailing\n",
        "a: 'x # y'\n",
        "b: \"x # y\"\n",
        "c: it's # real\n",
        "d: a#b\n",
        "url: https://x/#frag\n",
    );

    assert_eq!(lines(Syntax::Yaml, source), vec![1, 2, 5]);
}

#[test]
fn test_yaml_counts_shell_comments_in_run_blocks() {
    let source = concat!(
        "steps:\n",
        "  - run: |\n",
        "      # shell comment\n",
        "      echo hi # trailing\n",
        "      cat > f << 'EOF'\n",
        "      # markdown heading\n",
        "      EOF\n",
        "  - name: next # yaml\n",
    );

    assert_eq!(lines(Syntax::Yaml, source), vec![3, 4, 8]);
}

#[test]
fn test_yaml_counts_javascript_comments_in_script_blocks() {
    let source = concat!(
        "with:\n",
        "  script: |\n",
        "    // js comment\n",
        "    const a = '# not';\n",
        "after: 1\n",
    );

    assert_eq!(texts(Syntax::Yaml, source), vec!["// js comment"]);
}

#[test]
fn test_yaml_ignores_text_block_scalars() {
    let source = concat!(
        "body: |\n",
        "  # Heading\n",
        "  text\n",
        "message: >-\n",
        "  # also text\n",
        "# real\n",
    );

    assert_eq!(lines(Syntax::Yaml, source), vec![6]);
}

#[test]
fn test_yaml_block_scalar_header_comment_is_counted() {
    let source = "run: | # explain\n  echo hi\n";

    assert_eq!(lines(Syntax::Yaml, source), vec![1]);
}

#[test]
fn test_yaml_exempts_language_server_directive() {
    let source = "# yaml-language-server: $schema=x.json\nname: a\n";

    assert!(find_comments(Syntax::Yaml, source).is_empty());
}

#[test]
fn test_toml_counts_comments_outside_strings() {
    let source = concat!(
        "# lead\n",
        "a = \"#x\" # trailing\n",
        "b = '#y'\n",
        "c = \"\"\"\n# in string\n\"\"\"\n",
        "d = '''\n# literal\n'''\n",
    );

    assert_eq!(lines(Syntax::Toml, source), vec![1, 2]);
}

#[test]
fn test_robot_counts_comment_cells_and_sections() {
    let source = concat!(
        "*** Settings ***\n",
        "# lead\n",
        "Library    X    # cell comment\n",
        "Log    issue #144 stays\n",
        "Log    \\#escaped\n",
        "*** Comments ***\n",
        "free text\n",
        "*** Test Cases ***\n",
        "Case\n",
    );

    assert_eq!(lines(Syntax::Robot, source), vec![2, 3, 7]);
}

#[test]
fn test_batch_counts_rem_and_double_colon() {
    let source = "@echo off\nrem one\n@REM two\n:: three\nremove-item x\nrem\n";

    assert_eq!(lines(Syntax::Batch, source), vec![2, 3, 4, 6]);
}

#[test]
fn test_hash_lines_counts_lines_starting_with_hash() {
    let source = "# lead\n/target\nfile\\#name\n  # indented\n";

    assert_eq!(lines(Syntax::HashLine, source), vec![1, 4]);
}

#[test]
fn test_crlf_line_endings_are_trimmed() {
    let source = "x = 1  # note\r\ny = 2\r\n";

    assert_eq!(texts(Syntax::Python, source), vec!["# note"]);
}

#[test]
fn test_render_and_parse_baseline_round_trip() {
    let original = counts(&[("a/b.rs", 3), (".github/x.yml", 1)]);

    let parsed = parse_baseline(&render_baseline(&original)).unwrap();

    assert_eq!(parsed, original);
}

#[test]
fn test_render_baseline_omits_zero_counts() {
    let rendered = render_baseline(&counts(&[("a.rs", 0), ("b.rs", 2)]));

    assert!(!rendered.contains("a.rs"));
    assert!(rendered.contains("\"b.rs\" = 2"));
}

#[test]
fn test_parse_baseline_without_files_table_is_empty() {
    assert!(parse_baseline("").unwrap().is_empty());
}

#[test]
fn test_parse_baseline_rejects_negative_count() {
    let err = parse_baseline("[files]\n\"a.rs\" = -1\n").unwrap_err();

    assert!(err.to_string().contains("non-negative integer"));
}

#[test]
fn test_parse_baseline_rejects_non_table_files() {
    assert!(parse_baseline("files = 3\n").is_err());
}

#[test]
fn test_check_comments_passes_when_counts_match_baseline() {
    let system = repo(
        &[("a.rs", "// one\n// two\n"), ("README.md", "# heading\n")],
        Some("[files]\n\"a.rs\" = 2\n"),
    );

    assert!(check_comments(&system).is_ok());
}

#[test]
fn test_check_comments_fails_when_a_file_exceeds_its_baseline() {
    let system = repo(
        &[("a.rs", "// one\n// two\n")],
        Some("[files]\n\"a.rs\" = 1\n"),
    );

    let err = check_comments(&system).unwrap_err();

    assert!(err.to_string().contains("exceed the comment baseline"));
}

#[test]
fn test_check_comments_fails_for_new_file_with_comments() {
    let system = repo(&[("new.py", "# fresh\n")], Some("[files]\n"));

    assert!(check_comments(&system).is_err());
}

#[test]
fn test_check_comments_treats_missing_baseline_as_empty() {
    let system = repo(&[("a.rs", "// one\n"), ("b.rs", "fn f() {}\n")], None);

    assert!(check_comments(&system).is_err());
}

#[test]
fn test_check_comments_passes_without_comments_or_baseline() {
    let system = repo(&[("a.rs", "fn f() {}\n")], None);

    assert!(check_comments(&system).is_ok());
}

#[test]
fn test_check_comments_fails_when_baseline_is_stale() {
    let system = repo(&[("a.rs", "// one\n")], Some("[files]\n\"a.rs\" = 2\n"));

    let err = check_comments(&system).unwrap_err();

    assert!(err.to_string().contains("stale"));
}

#[test]
fn test_check_comments_fails_when_baseline_lists_a_clean_file() {
    let system = repo(
        &[("a.rs", "fn f() {}\n")],
        Some("[files]\n\"gone.rs\" = 1\n"),
    );

    assert!(check_comments(&system).is_err());
}

#[test]
fn test_check_comments_skips_non_utf8_files() {
    let mut system = MockCommentsSystemMock::new();
    system
        .expect_list_tracked_files()
        .returning(|| Ok(vec!["bin.rs".to_owned()]));
    system.expect_path_exists().returning(|_| false);
    system
        .expect_read_file()
        .returning(|_| Ok(vec![b'/', b'/', 0xFF]));

    assert!(check_comments(&system).is_ok());
}

#[test]
fn test_update_baseline_lowers_counts_and_drops_clean_files() {
    let mut system = repo(
        &[("a.rs", "// one\n"), ("b.rs", "fn f() {}\n")],
        Some("[files]\n\"a.rs\" = 3\n\"b.rs\" = 1\n"),
    );
    let written = Arc::new(Mutex::new(String::new()));
    let sink = Arc::clone(&written);
    system
        .expect_write_file()
        .withf(|path, _| path == Path::new(BASELINE_PATH))
        .times(1)
        .returning(move |_, contents| {
            *sink.lock().unwrap() = contents.to_owned();
            Ok(())
        });

    update_comment_baseline(&system).unwrap();

    let baseline = parse_baseline(&written.lock().unwrap()).unwrap();
    assert_eq!(baseline, counts(&[("a.rs", 1)]));
}

#[test]
fn test_update_baseline_refuses_to_raise_a_count() {
    let mut system = repo(
        &[("a.rs", "// one\n// two\n")],
        Some("[files]\n\"a.rs\" = 1\n"),
    );
    system.expect_write_file().times(0);

    let err = update_comment_baseline(&system).unwrap_err();

    assert!(err.to_string().contains("exceed the comment baseline"));
}

#[test]
fn test_update_baseline_bootstraps_a_missing_baseline() {
    let mut system = repo(&[("a.yml", "# one\nk: v # two\n")], None);
    let written = Arc::new(Mutex::new(String::new()));
    let sink = Arc::clone(&written);
    system
        .expect_write_file()
        .times(1)
        .returning(move |_, contents| {
            *sink.lock().unwrap() = contents.to_owned();
            Ok(())
        });

    update_comment_baseline(&system).unwrap();

    let baseline = parse_baseline(&written.lock().unwrap()).unwrap();
    assert_eq!(baseline, counts(&[("a.yml", 2)]));
}

#[test]
fn test_list_comments_prints_every_counted_line() {
    let system = repo(
        &[
            ("b.py", "x = 1  # two\n"),
            ("a.rs", "// one\nfn f() {}\n"),
            ("c.md", "# heading\n"),
        ],
        None,
    );

    let listing = list_comments(&system).unwrap();

    assert_eq!(listing, "a.rs:1: // one\nb.py:1: # two\n");
}

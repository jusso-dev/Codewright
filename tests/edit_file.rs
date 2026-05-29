use codewright::tools::{ToolContext, ToolDispatcher};
use serde_json::json;
use std::fs;
use tempfile::tempdir;

fn dispatcher(root: &tempfile::TempDir) -> ToolDispatcher {
    ToolDispatcher::new(ToolContext::new(root.path(), true, false).unwrap())
}

#[test]
fn exact_replacement_works() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("file.txt"), "hello world").unwrap();
    let mut tools = dispatcher(&root);

    let result = tools.execute(
        "edit_file",
        json!({"path":"file.txt","find":"world","replace":"agent"}),
    );

    assert!(result.ok, "{result:?}");
    assert_eq!(
        fs::read_to_string(root.path().join("file.txt")).unwrap(),
        "hello agent"
    );
}

#[test]
fn missing_text_returns_error() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("file.txt"), "hello world").unwrap();
    let mut tools = dispatcher(&root);

    let result = tools.execute(
        "edit_file",
        json!({"path":"file.txt","find":"missing","replace":"agent"}),
    );

    assert!(!result.ok);
    assert!(result.error.unwrap().contains("not found"));
}

#[test]
fn multiple_matches_are_ambiguous() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("file.txt"), "one one").unwrap();
    let mut tools = dispatcher(&root);

    let result = tools.execute(
        "edit_file",
        json!({"path":"file.txt","find":"one","replace":"two"}),
    );

    assert!(!result.ok);
    assert!(result.error.unwrap().contains("matched 2 times"));
}

#[test]
fn replace_all_works() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("file.txt"), "one one").unwrap();
    let mut tools = dispatcher(&root);

    let result = tools.execute(
        "edit_file",
        json!({"path":"file.txt","find":"one","replace":"two","replace_all":true}),
    );

    assert!(result.ok, "{result:?}");
    assert_eq!(
        fs::read_to_string(root.path().join("file.txt")).unwrap(),
        "two two"
    );
}

#[test]
fn replace_line_preserves_indentation() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("file.txt"), "first\n    old text\nlast\n").unwrap();
    let mut tools = dispatcher(&root);

    let result = tools.execute(
        "replace_line",
        json!({"path":"file.txt","contains":"old text","replace":"new text"}),
    );

    assert!(result.ok, "{result:?}");
    assert_eq!(
        fs::read_to_string(root.path().join("file.txt")).unwrap(),
        "first\n    new text\nlast\n"
    );
}

#[test]
fn replace_line_multiple_matches_are_ambiguous() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("file.txt"), "old\nold\n").unwrap();
    let mut tools = dispatcher(&root);

    let result = tools.execute(
        "replace_line",
        json!({"path":"file.txt","contains":"old","replace":"new"}),
    );

    assert!(!result.ok);
    assert!(result.error.unwrap().contains("multiple lines"));
}

#[test]
fn replace_line_can_use_token_overlap_when_contains_is_imperfect() {
    let root = tempdir().unwrap();
    fs::write(
        root.path().join("page.tsx"),
        "  <h1>\n    To get started, edit the page.tsx file.\n  </h1>\n",
    )
    .unwrap();
    let mut tools = dispatcher(&root);

    let result = tools.execute(
        "replace_line",
        json!({
            "path":"page.tsx",
            "contains":"To get started should become Hello from codewright Next.js",
            "replace":"Hello from codewright Next.js"
        }),
    );

    assert!(result.ok, "{result:?}");
    assert_eq!(
        fs::read_to_string(root.path().join("page.tsx")).unwrap(),
        "  <h1>\n    Hello from codewright Next.js\n  </h1>\n"
    );
}

#[test]
fn replace_line_accepts_common_argument_aliases() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("file.txt"), "old value\n").unwrap();
    let mut tools = dispatcher(&root);

    let result = tools.execute(
        "replace_line",
        json!({"path":"file.txt","searchText":"old","newText":"new value"}),
    );

    assert!(result.ok, "{result:?}");
    assert_eq!(
        fs::read_to_string(root.path().join("file.txt")).unwrap(),
        "new value\n"
    );
}

#[test]
fn replace_line_accepts_line_number() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("file.txt"), "first\nsecond\nthird\n").unwrap();
    let mut tools = dispatcher(&root);

    let result = tools.execute(
        "replace_line",
        json!({"path":"file.txt","line_number":2,"new_content":"changed"}),
    );

    assert!(result.ok, "{result:?}");
    assert_eq!(
        fs::read_to_string(root.path().join("file.txt")).unwrap(),
        "first\nchanged\nthird\n"
    );
}

#[test]
fn replace_line_rejects_multiline_replacement() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("file.txt"), "first\nsecond\n").unwrap();
    let mut tools = dispatcher(&root);

    let result = tools.execute(
        "replace_line",
        json!({"path":"file.txt","line_number":1,"replace":"one\ntwo"}),
    );

    assert!(!result.ok);
    assert!(
        result
            .error
            .unwrap()
            .contains("replacement must be a single line")
    );
}

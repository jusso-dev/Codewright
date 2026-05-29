use codewright::tools::{ToolContext, ToolDispatcher};
use serde_json::json;
use std::fs;
use tempfile::tempdir;

#[test]
fn finds_expected_lines_and_skips_ignored_dirs() {
    let root = tempdir().unwrap();
    fs::create_dir_all(root.path().join("src")).unwrap();
    fs::create_dir_all(root.path().join("node_modules/pkg")).unwrap();
    fs::create_dir_all(root.path().join(".git")).unwrap();
    fs::write(root.path().join("src/main.rs"), "let metadata = true;\n").unwrap();
    fs::write(root.path().join("node_modules/pkg/index.js"), "metadata\n").unwrap();
    fs::write(root.path().join(".git/config"), "metadata\n").unwrap();
    let context = ToolContext::new(root.path(), true, false).unwrap();
    let mut tools = ToolDispatcher::new(context);

    let result = tools.execute("grep", json!({"pattern":"metadata","path":"."}));

    assert!(result.ok, "{result:?}");
    let output = result.output.unwrap();
    assert!(output.contains("src/main.rs:1:let metadata = true;"));
    assert!(!output.contains("node_modules"));
    assert!(!output.contains(".git/config"));
}

#[test]
fn limits_results() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("file.txt"), "hit\nhit\nhit\n").unwrap();
    let mut context = ToolContext::new(root.path(), true, false).unwrap();
    context.set_grep_limit(2);
    let mut tools = ToolDispatcher::new(context);

    let result = tools.execute("grep", json!({"pattern":"hit","path":"."}));

    assert!(result.ok, "{result:?}");
    let output = result.output.unwrap();
    assert_eq!(output.matches("file.txt:").count(), 2);
    assert!(output.contains("limit reached"));
}

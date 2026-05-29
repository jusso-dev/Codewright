use codewright::tools::{ToolContext, ToolDispatcher};
use serde_json::json;
use std::fs;
use tempfile::tempdir;

#[test]
fn yolo_tools_can_change_dir_create_dir_and_write_outside_startup_root() {
    let root = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let outside_path = outside.path().to_string_lossy().to_string();
    let mut tools = ToolDispatcher::new(ToolContext::yolo(root.path(), true, false).unwrap());

    let cd_result = tools.execute(
        "change_dir",
        json!({
            "path": outside_path
        }),
    );

    assert!(cd_result.ok, "{cd_result:?}");

    let mkdir_result = tools.execute(
        "create_dir",
        json!({
            "path": "python-app"
        }),
    );

    assert!(mkdir_result.ok, "{mkdir_result:?}");
    assert!(outside.path().join("python-app").is_dir());

    let write_result = tools.execute(
        "write_file",
        json!({
            "path": "python-app/hello.py",
            "content": "print('hello world')\n"
        }),
    );

    assert!(write_result.ok, "{write_result:?}");
    assert_eq!(
        fs::read_to_string(outside.path().join("python-app/hello.py")).unwrap(),
        "print('hello world')\n"
    );
}

#[test]
fn workspace_tools_still_reject_outside_paths() {
    let root = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let outside_path = outside.path().to_string_lossy().to_string();
    let mut tools = ToolDispatcher::new(ToolContext::new(root.path(), true, false).unwrap());

    let result = tools.execute(
        "change_dir",
        json!({
            "path": outside_path
        }),
    );

    assert!(!result.ok);
    assert!(result.error.unwrap().contains("outside"));
}

#[test]
fn delete_file_removes_files_with_auto_approve() {
    let root = tempdir().unwrap();
    let path = root.path().join("remove-me.txt");
    fs::write(&path, "delete me").unwrap();
    let mut tools = ToolDispatcher::new(ToolContext::new(root.path(), true, false).unwrap());

    let result = tools.execute(
        "delete_file",
        json!({
            "path": "remove-me.txt"
        }),
    );

    assert!(result.ok, "{result:?}");
    assert!(!path.exists());
}

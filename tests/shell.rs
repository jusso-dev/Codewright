use codewright::tools::shell::{CommandRisk, classify_command, normalize_script_command};
use codewright::tools::{ToolContext, ToolDispatcher};
use serde_json::json;
use std::fs;
use tempfile::tempdir;

#[test]
fn safe_command_runs() {
    let root = tempdir().unwrap();
    let context = ToolContext::new(root.path(), true, false).unwrap();
    let mut tools = ToolDispatcher::new(context);

    let result = tools.execute("run_shell", json!({"command":"pwd"}));

    assert!(result.ok, "{result:?}");
    assert!(
        result
            .output
            .unwrap()
            .contains(root.path().to_str().unwrap())
    );
}

#[test]
fn blocked_command_is_rejected() {
    assert_eq!(classify_command("rm -rf /"), CommandRisk::Blocked);

    let root = tempdir().unwrap();
    let context = ToolContext::new(root.path(), true, false).unwrap();
    let mut tools = ToolDispatcher::new(context);

    let result = tools.execute("run_shell", json!({"command":"rm -rf /"}));

    assert!(!result.ok);
    assert!(result.error.unwrap().contains("blocked"));
}

#[test]
fn timeout_is_reported() {
    let root = tempdir().unwrap();
    let context = ToolContext::new(root.path(), true, false).unwrap();
    let mut tools = ToolDispatcher::new(context);

    let result = tools.execute(
        "run_shell",
        json!({"command":"python3 -c 'import time; time.sleep(2)'","timeout_seconds":1}),
    );

    assert!(!result.ok, "{result:?}");
    assert!(result.error.unwrap().contains("timed_out: true"));
}

#[test]
fn current_directory_is_respected() {
    let root = tempdir().unwrap();
    fs::create_dir(root.path().join("subdir")).unwrap();
    let context = ToolContext::new(root.path().join("subdir"), true, false).unwrap();
    let mut tools = ToolDispatcher::new(context);

    let result = tools.execute("run_shell", json!({"command":"pwd"}));

    assert!(result.ok, "{result:?}");
    assert!(result.output.unwrap().contains("subdir"));
}

#[test]
fn nonzero_exit_is_failure_with_output() {
    let root = tempdir().unwrap();
    let context = ToolContext::new(root.path(), true, false).unwrap();
    let mut tools = ToolDispatcher::new(context);

    let result = tools.execute(
        "run_shell",
        json!({"command":"python3 -c 'import sys; print(\"bad\"); sys.exit(7)'"}),
    );

    assert!(!result.ok);
    let error = result.error.unwrap();
    assert!(error.contains("exit_code: 7"));
    assert!(error.contains("bad"));
}

#[test]
fn direct_python_script_invocation_is_normalized() {
    assert_eq!(
        normalize_script_command("~/Desktop/app.py"),
        "python3 ~/Desktop/app.py"
    );

    let root = tempdir().unwrap();
    fs::write(root.path().join("hello.py"), "print('hello from script')\n").unwrap();
    let context = ToolContext::new(root.path(), true, false).unwrap();
    let mut tools = ToolDispatcher::new(context);

    let result = tools.execute("run_shell", json!({"command":"./hello.py"}));

    assert!(result.ok, "{result:?}");
    let output = result.output.unwrap();
    assert!(output.contains("normalized_command: python3 ./hello.py"));
    assert!(output.contains("hello from script"));
}

#[test]
fn cargo_run_is_safe() {
    assert_eq!(classify_command("cargo run -- --help"), CommandRisk::Safe);
}

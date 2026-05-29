use crate::tools::ToolContext;
use crate::types::ToolResult;
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::Value;
use std::io::Read;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const MAX_SHELL_OUTPUT: usize = 64 * 1024;

#[derive(Debug, Deserialize)]
struct RunShellArgs {
    command: String,
    timeout_seconds: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandRisk {
    Safe,
    Confirm,
    Blocked,
}

#[derive(Debug)]
pub struct ShellOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
}

pub fn run_shell(ctx: &ToolContext, args: Value) -> Result<ToolResult> {
    let args: RunShellArgs = serde_json::from_value(args).context("invalid run_shell args")?;
    let requested_command = args.command.trim();
    let command = normalize_script_command(requested_command);
    if command.is_empty() {
        bail!("command must not be empty");
    }

    match classify_command(&command) {
        CommandRisk::Blocked => {
            return Ok(ToolResult::failure(format!(
                "blocked dangerous command: {requested_command}"
            )));
        }
        CommandRisk::Confirm if !ctx.auto_approve() => {
            let approved =
                ctx.require_approval(&format!("The agent wants to run: {requested_command}"))?;
            if !approved {
                return Ok(ToolResult::failure("command was not approved"));
            }
        }
        CommandRisk::Confirm | CommandRisk::Safe => {}
    }

    if ctx.dry_run() {
        return Ok(ToolResult::success(format!(
            "dry run: would run in {}: {command}",
            ctx.current_dir().display()
        )));
    }

    let timeout = args
        .timeout_seconds
        .map(Duration::from_secs)
        .unwrap_or_else(|| ctx.shell_timeout());
    let output = run_command(&command, ctx.current_dir(), timeout)?;
    let mut rendered = format!("exit_code: {}\n", output.exit_code);
    if command != requested_command {
        rendered.push_str(&format!("normalized_command: {command}\n"));
    }
    if output.timed_out {
        rendered.push_str(&format!(
            "timed_out: true ({} seconds)\n",
            timeout.as_secs()
        ));
    }
    rendered.push_str("stdout:\n");
    rendered.push_str(&output.stdout);
    if !output.stdout.ends_with('\n') {
        rendered.push('\n');
    }
    rendered.push_str("stderr:\n");
    rendered.push_str(&output.stderr);

    let rendered = truncate_output(rendered);
    if output.timed_out {
        Ok(ToolResult::failure(rendered))
    } else if output.exit_code == 0 {
        Ok(ToolResult::success(rendered))
    } else {
        Ok(ToolResult::failure(rendered))
    }
}

pub fn classify_command(command: &str) -> CommandRisk {
    let normalized = normalize_command(command);
    if is_blocked(&normalized) {
        return CommandRisk::Blocked;
    }
    if is_safe(&normalized) {
        return CommandRisk::Safe;
    }
    if is_confirm(&normalized) {
        return CommandRisk::Confirm;
    }
    CommandRisk::Confirm
}

pub fn normalize_script_command(command: &str) -> String {
    let trimmed = command.trim();
    if is_direct_python_script_invocation(trimmed) {
        format!("python3 {trimmed}")
    } else {
        trimmed.to_string()
    }
}

pub fn run_command(command: &str, cwd: &std::path::Path, timeout: Duration) -> Result<ShellOutput> {
    let mut child = Command::new("sh")
        .arg("-c")
        .arg(command)
        .current_dir(cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("failed to spawn command: {command}"))?;

    let stdout = child.stdout.take().context("failed to capture stdout")?;
    let stderr = child.stderr.take().context("failed to capture stderr")?;

    let stdout_handle = thread::spawn(move || read_pipe(stdout));
    let stderr_handle = thread::spawn(move || read_pipe(stderr));

    let start = Instant::now();
    let mut timed_out = false;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() >= timeout {
            timed_out = true;
            let _ = child.kill();
            break child.wait()?;
        }
        thread::sleep(Duration::from_millis(20));
    };

    let stdout = stdout_handle
        .join()
        .unwrap_or_else(|_| Err(anyhow::anyhow!("stdout reader panicked")))?;
    let stderr = stderr_handle
        .join()
        .unwrap_or_else(|_| Err(anyhow::anyhow!("stderr reader panicked")))?;

    Ok(ShellOutput {
        exit_code: status.code().unwrap_or(-1),
        stdout,
        stderr,
        timed_out,
    })
}

fn read_pipe<R: Read>(mut reader: R) -> Result<String> {
    let mut output = String::new();
    reader.read_to_string(&mut output)?;
    Ok(output)
}

fn normalize_command(command: &str) -> String {
    command
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

fn is_direct_python_script_invocation(command: &str) -> bool {
    let lower = command.to_ascii_lowercase();
    if lower.starts_with("python ") || lower.starts_with("python3 ") {
        return false;
    }
    if command.contains('|')
        || command.contains(';')
        || command.contains('&')
        || command.contains('>')
        || command.contains('<')
    {
        return false;
    }

    command
        .split_whitespace()
        .next()
        .map(|first| {
            first.ends_with(".py")
                || first.ends_with(".py'")
                || first.ends_with(".py\"")
                || first.ends_with(".py`")
        })
        .unwrap_or(false)
}

fn is_blocked(command: &str) -> bool {
    let blocked_contains = [
        "sudo ",
        " rm -rf /",
        "rm -rf /",
        " rm -fr /",
        "rm -fr /",
        "rm -rf *",
        "rm -fr *",
        "chmod -r",
        "chown -r",
        "mkfs",
        "shutdown",
        "reboot",
        "curl ",
        "wget ",
        "printenv",
    ];

    if blocked_contains
        .iter()
        .any(|needle| command.contains(needle))
    {
        if command.contains("curl ") || command.contains("wget ") {
            return command.contains("| sh")
                || command.contains("| bash")
                || command.contains("| zsh");
        }
        return true;
    }

    command == "env" || command.starts_with("env ") || command == "dd" || command.starts_with("dd ")
}

fn is_safe(command: &str) -> bool {
    command == "ls"
        || command.starts_with("ls ")
        || command == "pwd"
        || safe_cat(command)
        || command == "cargo build"
        || command.starts_with("cargo build ")
        || command == "cargo test"
        || command.starts_with("cargo test ")
        || command == "cargo clippy"
        || command.starts_with("cargo clippy ")
        || command == "cargo fmt"
        || command.starts_with("cargo fmt ")
        || command == "cargo run"
        || command.starts_with("cargo run ")
        || command == "go build"
        || command.starts_with("go build ")
        || command == "go test"
        || command.starts_with("go test ")
        || command == "python --version"
        || command == "python3 --version"
        || command == "node --version"
        || command == "npm run build"
        || command.starts_with("npm run build ")
        || command == "npm run lint"
        || command.starts_with("npm run lint ")
        || command.starts_with("python ")
        || command.starts_with("python3 ")
        || command.starts_with("go run ")
}

fn safe_cat(command: &str) -> bool {
    command.starts_with("cat ") && !command.contains(".env")
}

fn is_confirm(command: &str) -> bool {
    command == "npm install"
        || command.starts_with("npm install ")
        || command.starts_with("npm i ")
        || command.starts_with("npx create-next-app")
        || command.starts_with("cargo add ")
        || command.starts_with("go get ")
        || command.starts_with("pip install ")
        || command.starts_with("pip3 install ")
        || command == "git init"
        || command.starts_with("git init ")
        || command.starts_with("cargo new ")
        || command.starts_with("cargo init")
}

fn truncate_output(mut output: String) -> String {
    if output.len() <= MAX_SHELL_OUTPUT {
        return output;
    }
    output.truncate(MAX_SHELL_OUTPUT);
    output.push_str("\n[warning: shell output truncated]");
    output
}

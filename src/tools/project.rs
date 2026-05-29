use crate::tools::ToolContext;
use crate::tools::shell::{ShellOutput, run_command, run_shell};
use crate::types::ToolResult;
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::{Value, json};
use std::fs;
use std::process::Command;
use std::time::Duration;

const COMMON_FILES: &[&str] = &[
    "package.json",
    "Cargo.toml",
    "go.mod",
    "pyproject.toml",
    "requirements.txt",
    "README.md",
    ".git",
];

#[derive(Debug, Deserialize)]
struct ChangeDirArgs {
    path: String,
}

#[derive(Debug, Deserialize)]
struct CreateNextAppArgs {
    name: String,
    #[serde(default = "default_true")]
    typescript: bool,
    #[serde(default = "default_true")]
    tailwind: bool,
    #[serde(default = "default_true")]
    app_router: bool,
}

fn default_true() -> bool {
    true
}

pub fn change_dir(ctx: &mut ToolContext, args: Value) -> Result<ToolResult> {
    let args: ChangeDirArgs = serde_json::from_value(args).context("invalid change_dir args")?;
    ctx.set_current_dir(&args.path)?;
    Ok(ToolResult::success(format!(
        "current directory: {}",
        ctx.current_dir().display()
    )))
}

pub fn current_dir(ctx: &ToolContext, _args: Value) -> Result<ToolResult> {
    Ok(ToolResult::success(ctx.current_dir().display().to_string()))
}

pub fn create_next_app(ctx: &mut ToolContext, args: Value) -> Result<ToolResult> {
    let args = parse_create_next_app_args(args)?;
    validate_project_name(&args.name)?;

    let mut command = format!("npx create-next-app@latest {}", shell_escape(&args.name));
    if args.typescript {
        command.push_str(" --ts");
    } else {
        command.push_str(" --js");
    }
    if args.tailwind {
        command.push_str(" --tailwind");
    }
    command.push_str(" --eslint");
    if args.app_router {
        command.push_str(" --app");
    }
    command.push_str(" --src-dir --import-alias \"@/*\" --use-npm --yes --disable-git");

    let result = run_shell(
        ctx,
        json!({
            "command": command,
            "timeout_seconds": 600
        }),
    )?;

    if ctx.dry_run() || !result.ok {
        return Ok(result);
    }

    let app_path = ctx.resolve_existing(&args.name)?;
    if !app_path.is_dir() {
        bail!(
            "create-next-app completed but {} is not a directory",
            args.name
        );
    }
    ctx.set_current_dir(&args.name)?;

    let mut entries = Vec::new();
    for entry in fs::read_dir(&app_path)? {
        let entry = entry?;
        let metadata = entry.metadata()?;
        let suffix = if metadata.is_dir() { "/" } else { "" };
        entries.push(format!("{}{}", entry.file_name().to_string_lossy(), suffix));
    }
    entries.sort();

    let mut output = result.output.unwrap_or_default();
    output.push_str("\n\nVerified app directory exists.");
    output.push_str(&format!(
        "\nChanged current directory to {}.",
        ctx.current_dir().display()
    ));
    output.push_str("\nGenerated files:\n");
    output.push_str(&entries.join("\n"));

    Ok(ToolResult::success(output))
}

fn parse_create_next_app_args(args: Value) -> Result<CreateNextAppArgs> {
    let object = args
        .as_object()
        .context("invalid create_next_app args: expected object")?;
    let name = string_arg(
        object,
        &[
            "name",
            "project_name",
            "projectName",
            "app_name",
            "appName",
            "directory",
            "dir",
        ],
        "create_next_app",
    )?;
    let typescript = optional_bool_arg(
        object,
        &[
            "typescript",
            "typeScript",
            "ts",
            "use_typescript",
            "useTypeScript",
        ],
    )
    .unwrap_or(true);
    let tailwind =
        optional_bool_arg(object, &["tailwind", "use_tailwind", "useTailwind"]).unwrap_or(true);
    let app_router = optional_bool_arg(
        object,
        &[
            "app_router",
            "appRouter",
            "use_app_router",
            "useAppRouter",
            "app",
        ],
    )
    .unwrap_or(true);

    Ok(CreateNextAppArgs {
        name,
        typescript,
        tailwind,
        app_router,
    })
}

pub fn git_diff(ctx: &ToolContext, _args: Value) -> Result<ToolResult> {
    let status = Command::new("git")
        .arg("-C")
        .arg(ctx.current_dir())
        .arg("rev-parse")
        .arg("--is-inside-work-tree")
        .output()
        .context("failed to run git")?;
    if !status.status.success() {
        return Ok(ToolResult::failure(
            "current directory is not inside a git repository",
        ));
    }

    let output = run_command("git diff -- .", ctx.current_dir(), Duration::from_secs(30))?;
    Ok(ToolResult::success(render_shell_output(output, 64 * 1024)))
}

pub fn summarize_project(ctx: &ToolContext, _args: Value) -> Result<ToolResult> {
    Ok(ToolResult::success(summarize_project_for_prompt(ctx)))
}

pub fn summarize_project_for_prompt(ctx: &ToolContext) -> String {
    let detected = detect_common_files(ctx);
    let project_type = detect_project_type(&detected);
    let commands = likely_commands(&detected);
    let structure = compact_structure(ctx);

    format!(
        "Workspace summary:\n- Root: {}\n- Current dir: {}\n- Detected: {}\n- Likely project type: {}\n- Likely commands: {}\n- Top-level structure:\n{}",
        ctx.root().display(),
        ctx.current_dir().display(),
        if detected.is_empty() {
            "none".to_string()
        } else {
            detected.join(", ")
        },
        project_type,
        if commands.is_empty() {
            "unknown".to_string()
        } else {
            commands.join(", ")
        },
        structure
    )
}

fn detect_common_files(ctx: &ToolContext) -> Vec<String> {
    COMMON_FILES
        .iter()
        .filter(|name| ctx.current_dir().join(name).exists())
        .map(|name| (*name).to_string())
        .collect()
}

fn detect_project_type(detected: &[String]) -> &'static str {
    if detected.iter().any(|item| item == "package.json") {
        "Node/JavaScript or Next.js"
    } else if detected.iter().any(|item| item == "Cargo.toml") {
        "Rust"
    } else if detected.iter().any(|item| item == "go.mod") {
        "Go"
    } else if detected
        .iter()
        .any(|item| item == "pyproject.toml" || item == "requirements.txt")
    {
        "Python"
    } else {
        "unknown"
    }
}

fn likely_commands(detected: &[String]) -> Vec<&'static str> {
    let mut commands = Vec::new();
    if detected.iter().any(|item| item == "package.json") {
        commands.extend(["npm run build", "npm run lint"]);
    }
    if detected.iter().any(|item| item == "Cargo.toml") {
        commands.extend(["cargo test", "cargo build"]);
    }
    if detected.iter().any(|item| item == "go.mod") {
        commands.extend(["go test ./...", "go build ./..."]);
    }
    if detected
        .iter()
        .any(|item| item == "pyproject.toml" || item == "requirements.txt")
    {
        commands.push("python -m pytest");
    }
    commands
}

fn compact_structure(ctx: &ToolContext) -> String {
    let mut rows = Vec::new();
    let Ok(entries) = fs::read_dir(ctx.current_dir()) else {
        return "- <failed to read directory>".to_string();
    };

    for entry in entries.flatten().take(40) {
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().to_string();
        if matches!(
            name.as_str(),
            ".git" | "node_modules" | ".next" | "dist" | "build" | "target"
        ) {
            rows.push(format!("- {name}/ (ignored)"));
            continue;
        }
        let suffix = if metadata.is_dir() { "/" } else { "" };
        rows.push(format!("- {name}{suffix}"));
    }
    rows.sort();

    if rows.is_empty() {
        "- (empty)".to_string()
    } else {
        rows.join("\n")
    }
}

fn validate_project_name(name: &str) -> Result<()> {
    if name.trim().is_empty() {
        bail!("project name must not be empty");
    }
    if name.contains('/') || name.contains('\\') || name.contains("..") {
        bail!("project name must be a simple directory name");
    }
    Ok(())
}

fn string_arg(
    object: &serde_json::Map<String, Value>,
    names: &[&str],
    tool_name: &str,
) -> Result<String> {
    for name in names {
        if let Some(value) = object.get(*name) {
            if let Some(value) = value.as_str() {
                return Ok(value.to_string());
            }
            bail!("invalid {tool_name} args: {name} must be a string");
        }
    }

    bail!(
        "invalid {tool_name} args: missing one of {}; received keys: {}",
        names.join(", "),
        received_keys(object)
    );
}

fn optional_bool_arg(object: &serde_json::Map<String, Value>, names: &[&str]) -> Option<bool> {
    names
        .iter()
        .filter_map(|name| object.get(*name))
        .find_map(|value| {
            value.as_bool().or_else(|| {
                value.as_str().and_then(|text| match text {
                    "true" | "yes" => Some(true),
                    "false" | "no" => Some(false),
                    _ => None,
                })
            })
        })
}

fn received_keys(object: &serde_json::Map<String, Value>) -> String {
    let mut keys = object.keys().cloned().collect::<Vec<_>>();
    keys.sort();
    if keys.is_empty() {
        "(none)".to_string()
    } else {
        keys.join(", ")
    }
}

fn shell_escape(value: &str) -> String {
    if value
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    {
        value.to_string()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

fn render_shell_output(output: ShellOutput, limit: usize) -> String {
    let mut rendered = format!(
        "exit_code: {}\nstdout:\n{}",
        output.exit_code, output.stdout
    );
    if !output.stdout.ends_with('\n') {
        rendered.push('\n');
    }
    rendered.push_str("stderr:\n");
    rendered.push_str(&output.stderr);
    if rendered.len() > limit {
        rendered.truncate(limit);
        rendered.push_str("\n[warning: output truncated]");
    }
    rendered
}

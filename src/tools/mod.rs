pub mod fs;
pub mod project;
pub mod shell;

use crate::safety::{PathMode, Workspace};
use crate::types::ToolResult;
use anyhow::{Context, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const DEFAULT_READ_LIMIT: usize = 64 * 1024;
pub const DEFAULT_GREP_LIMIT: usize = 100;
pub const DEFAULT_SHELL_TIMEOUT_SECS: u64 = 30;

#[derive(Debug, Clone)]
pub struct ToolContext {
    workspace: Workspace,
    auto_approve: bool,
    dry_run: bool,
    read_limit: usize,
    grep_limit: usize,
    shell_timeout: Duration,
}

impl ToolContext {
    pub fn new(root: impl AsRef<Path>, auto_approve: bool, dry_run: bool) -> Result<Self> {
        Self::with_path_mode(root, auto_approve, dry_run, PathMode::Workspace)
    }

    pub fn yolo(root: impl AsRef<Path>, auto_approve: bool, dry_run: bool) -> Result<Self> {
        Self::with_path_mode(root, auto_approve, dry_run, PathMode::Yolo)
    }

    pub fn with_path_mode(
        root: impl AsRef<Path>,
        auto_approve: bool,
        dry_run: bool,
        path_mode: PathMode,
    ) -> Result<Self> {
        Ok(Self {
            workspace: Workspace::with_mode(root, path_mode)?,
            auto_approve,
            dry_run,
            read_limit: DEFAULT_READ_LIMIT,
            grep_limit: DEFAULT_GREP_LIMIT,
            shell_timeout: Duration::from_secs(DEFAULT_SHELL_TIMEOUT_SECS),
        })
    }

    pub fn workspace(&self) -> &Workspace {
        &self.workspace
    }

    pub fn workspace_mut(&mut self) -> &mut Workspace {
        &mut self.workspace
    }

    pub fn root(&self) -> &Path {
        self.workspace.root()
    }

    pub fn current_dir(&self) -> &Path {
        self.workspace.current_dir()
    }

    pub fn path_mode(&self) -> PathMode {
        self.workspace.mode()
    }

    pub fn is_yolo(&self) -> bool {
        self.workspace.is_yolo()
    }

    pub fn set_current_dir(&mut self, path: impl AsRef<Path>) -> Result<()> {
        self.workspace.set_current_dir(path)
    }

    pub fn resolve_existing(&self, path: impl AsRef<Path>) -> Result<PathBuf> {
        self.workspace.resolve_existing(path)
    }

    pub fn resolve_for_write(&self, path: impl AsRef<Path>) -> Result<PathBuf> {
        self.workspace.resolve_for_write(path)
    }

    pub fn display_path(&self, path: impl AsRef<Path>) -> String {
        self.workspace.display_path(path)
    }

    pub fn auto_approve(&self) -> bool {
        self.auto_approve
    }

    pub fn dry_run(&self) -> bool {
        self.dry_run
    }

    pub fn read_limit(&self) -> usize {
        self.read_limit
    }

    pub fn grep_limit(&self) -> usize {
        self.grep_limit
    }

    pub fn set_grep_limit(&mut self, limit: usize) {
        self.grep_limit = limit;
    }

    pub fn shell_timeout(&self) -> Duration {
        self.shell_timeout
    }

    pub fn set_shell_timeout(&mut self, timeout: Duration) {
        self.shell_timeout = timeout;
    }

    pub fn require_approval(&self, action: &str) -> Result<bool> {
        if self.auto_approve {
            return Ok(true);
        }

        use std::io::{self, Write};
        println!("{action}");
        print!("Approve? [y/N] ");
        io::stdout().flush().context("failed to flush stdout")?;
        let mut answer = String::new();
        io::stdin()
            .read_line(&mut answer)
            .context("failed to read approval response")?;
        Ok(matches!(answer.trim().to_lowercase().as_str(), "y" | "yes"))
    }
}

pub struct ToolDispatcher {
    context: ToolContext,
}

impl ToolDispatcher {
    pub fn new(context: ToolContext) -> Self {
        Self { context }
    }

    pub fn context(&self) -> &ToolContext {
        &self.context
    }

    pub fn context_mut(&mut self) -> &mut ToolContext {
        &mut self.context
    }

    pub fn execute(&mut self, tool: &str, args: Value) -> ToolResult {
        match self.execute_inner(tool, args) {
            Ok(result) => result,
            Err(error) => ToolResult::failure(error.to_string()),
        }
    }

    pub fn system_prompt(&self) -> String {
        format!(
            "{}\n\n{}\n\n{}\n\n{}",
            BASE_SYSTEM_PROMPT,
            self.path_policy_prompt(),
            project::summarize_project_for_prompt(&self.context),
            self.runtime_summary()
        )
    }

    pub fn tool_definitions(&self) -> &'static str {
        TOOL_DEFINITIONS
    }

    fn runtime_summary(&self) -> String {
        format!(
            "Runtime settings:\n- Current directory: {}\n- Path mode: {}\n- Auto approve: {}\n- Dry run: {}\n- Max shell timeout: {} seconds",
            self.context.current_dir().display(),
            path_mode_label(self.context.path_mode()),
            self.context.auto_approve(),
            self.context.dry_run(),
            self.context.shell_timeout().as_secs()
        )
    }

    fn path_policy_prompt(&self) -> &'static str {
        if self.context.is_yolo() {
            "Path access mode: YOLO.\nThe host explicitly allows absolute paths, '~' home paths, parent-directory paths, and changing directories outside the startup workspace. You may create folders and files anywhere the operating system permits, but you must still inspect before editing, avoid destructive actions, and avoid reading secrets unless the user explicitly asks."
        } else {
            "Path access mode: WORKSPACE.\nYou must stay inside the workspace root. Do not use absolute paths unless they resolve inside the workspace. Do not use parent-directory paths."
        }
    }

    fn execute_inner(&mut self, tool: &str, args: Value) -> Result<ToolResult> {
        match tool {
            "list_dir" => fs::list_dir(&self.context, args),
            "read_file" => fs::read_file(&self.context, args),
            "create_dir" => fs::create_dir(&self.context, args),
            "delete_file" => fs::delete_file(&self.context, args),
            "write_file" => fs::write_file(&self.context, args),
            "edit_file" => fs::edit_file(&self.context, args),
            "replace_line" => fs::replace_line(&self.context, args),
            "grep" => fs::grep(&self.context, args),
            "run_shell" => shell::run_shell(&self.context, args),
            "change_dir" => project::change_dir(&mut self.context, args),
            "current_dir" => project::current_dir(&self.context, args),
            "create_next_app" => project::create_next_app(&mut self.context, args),
            "file_exists" => fs::file_exists(&self.context, args),
            "git_diff" => project::git_diff(&self.context, args),
            "summarize_project" => project::summarize_project(&self.context, args),
            other => Ok(ToolResult::failure(format!("unknown tool: {other}"))),
        }
    }
}

const BASE_SYSTEM_PROMPT: &str = r#"You are a local coding agent running inside a Rust CLI.
You help the user understand, create, edit, debug, and run code projects.
You have access to tools, but you must call them using strict JSON only.
You must never pretend you ran a command, read a file, edited a file, created a file, or built a project. If you need information, call a tool.
Current working directory is provided by the host.

When using tools:
- Prefer small, safe steps.
- Inspect before editing.
- Read files before modifying them.
- Make minimal targeted changes.
- Validate after changes.
- Run build/test/lint commands when relevant.
- Ask for approval before destructive, risky, network, or dependency-installing commands unless auto-approve is enabled.
- Respect the active path access mode provided by the host.
- Do not use absolute paths unless the host explicitly allows them.
- Do not claim success unless the tool result proves success.
- If a tool fails, inspect the error and try to fix it.
- If a run_shell tool result has ok=false, read stdout/stderr/exit_code in the error and repair before trying again.
- Read a file before editing it. If edit_file fails, call read_file and then retry with exact file text or rewrite the file with write_file.

You can use these tools:
1. list_dir
2. read_file
3. create_dir
4. delete_file
5. write_file
6. edit_file
7. replace_line
8. grep
9. run_shell
10. change_dir
11. current_dir
12. create_next_app
13. file_exists
14. git_diff
15. summarize_project

Tool selection guidance:
- Use create_dir and write_file for ordinary folders, scripts, Python apps, Go apps, Rust files, and simple projects.
- Use create_next_app only when the user explicitly asks for a Next.js app.
- To work on the Desktop in YOLO mode, use change_dir with "~/Desktop", then create_dir/write_file.
- Run Python files with run_shell command "python3 path/to/file.py"; do not use chmod for Python scripts.
- Run Go files with "go run path/to/file.go".
- Run Rust CLI projects with "cargo run -- <args>" from the Rust project directory after "cargo test" or "cargo build".
- For simple apps, include a runnable entrypoint and validate it with run_shell before returning final.
- In create_next_app App Router projects, edit src/app/page.tsx. Do not create src/pages/index.tsx. If a build says App Router and Pages Router both match "/", delete src/pages/index.tsx and rebuild.
- For simple one-line text changes, prefer replace_line over edit_file. The replace_line replacement must be one line only. Use edit_file for exact known text and write_file when replacing a whole file.

Response format rules:
You must respond with valid JSON only. No markdown. No prose outside JSON.

For final answers:
{
  "type": "final",
  "message": "Your response here"
}

For tool calls:
{
  "type": "tool_call",
  "tool": "tool_name",
  "args": {}
}"#;

const TOOL_DEFINITIONS: &str = r#"Available tools:
- list_dir {"path":"."}
- read_file {"path":"src/main.rs"}
- create_dir {"path":"python-app"}
- delete_file {"path":"src/pages/index.tsx"}
- write_file {"path":"src/main.rs","content":"full file content"}
- edit_file {"path":"src/main.rs","find":"old","replace":"new","replace_all":false}
- replace_line {"path":"src/app/page.tsx","contains":"To get started","replace":"Hello from codewright Next.js"}
- grep {"pattern":"metadata","path":"."}
- run_shell {"command":"cargo test","timeout_seconds":30}
- change_dir {"path":"my-app"}
- current_dir {}
- create_next_app {"name":"demo-app","typescript":true,"tailwind":true,"app_router":true}
- file_exists {"path":"package.json"}
- git_diff {}
- summarize_project {}"#;

fn path_mode_label(mode: PathMode) -> &'static str {
    match mode {
        PathMode::Workspace => "workspace",
        PathMode::Yolo => "yolo",
    }
}

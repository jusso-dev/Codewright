use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};

const RESET: &str = "\x1b[0m";
const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[2m";
const CYAN: &str = "\x1b[36m";
const GREEN: &str = "\x1b[32m";
const YELLOW: &str = "\x1b[33m";
const RED: &str = "\x1b[31m";

pub fn print_banner(
    model: &str,
    ollama_url: &str,
    cwd: &Path,
    yolo: bool,
    auto_approve: bool,
    dry_run: bool,
) {
    println!("{}", line());
    println!("{} {}", accent("codewright"), dim("local coding agent"));
    println!("{}", line());
    println!("  {} {}", label("model"), model);
    println!("  {} {}", label("ollama"), ollama_url);
    println!("  {} {}", label("cwd"), compact_path(cwd));
    println!(
        "  {} {}",
        label("mode"),
        if yolo {
            warn("yolo")
        } else {
            success("workspace")
        }
    );
    println!(
        "  {} {}",
        label("approval"),
        if auto_approve {
            warn("auto")
        } else {
            dim("manual")
        }
    );
    if dry_run {
        println!("  {} {}", label("writes"), warn("dry-run"));
    }
    println!("{}", dim("  /help for commands, /exit to quit"));
    println!("{}", line());
}

pub fn prompt(cwd: &Path, yolo: bool) -> String {
    let mode = if yolo { warn("yolo") } else { dim("workspace") };
    format!(
        "{} {} [{}]\n{} ",
        accent("codewright"),
        dim(&compact_path(cwd)),
        mode,
        success(">")
    )
}

pub fn help_text() -> String {
    [
        section("commands"),
        command("/help", "show this help"),
        command("/exit", "quit"),
        command("/clear", "clear conversation history"),
        command("/cwd [path]", "show or change current directory"),
        command("/model [name]", "show or change Ollama model"),
        command("/tools", "list tools"),
        command("/context", "show current workspace summary"),
    ]
    .join("\n")
}

pub fn print_assistant(message: &str) {
    println!("{} {}", accent("agent"), message);
}

pub fn print_info(message: &str) {
    println!("{} {}", success("ok"), message);
}

pub fn print_warning(message: &str) {
    println!("{} {}", warn("warn"), message);
}

pub fn print_error(message: &str) {
    eprintln!("{} {}", error("error"), message);
}

pub fn print_tool_start(tool: &str) {
    eprintln!("{} {}", dim("tool >"), tool);
}

pub fn print_tool_finish(tool: &str, ok: bool, error_message: Option<&str>) {
    let status = if ok { success("ok") } else { error("failed") };
    eprintln!("{} {} {}", dim("tool <"), tool, status);
    if !ok && let Some(error_message) = error_message {
        eprintln!("{} {}", dim("      "), truncate_line(error_message, 240));
    }
}

pub fn print_tool_output(output: &str) {
    println!("{}\n{}", section("tool output"), output);
}

fn command(name: &str, description: &str) -> String {
    format!("  {} {}", accent(&format!("{name:<14}")), dim(description))
}

fn section(name: &str) -> String {
    format!("{} {}", accent("::"), name)
}

fn line() -> String {
    dim("------------------------------------------------------------")
}

fn label(value: &str) -> String {
    dim(&format!("{value:<10}"))
}

fn accent(value: &str) -> String {
    if colors_enabled() {
        format!("{CYAN}{BOLD}{value}{RESET}")
    } else {
        value.to_string()
    }
}

fn success(value: &str) -> String {
    color(GREEN, value)
}

fn warn(value: &str) -> String {
    color(YELLOW, value)
}

fn error(value: &str) -> String {
    color(RED, value)
}

fn dim(value: &str) -> String {
    color(DIM, value)
}

fn color(code: &str, value: &str) -> String {
    if colors_enabled() {
        format!("{code}{value}{RESET}")
    } else {
        value.to_string()
    }
}

fn colors_enabled() -> bool {
    io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none()
}

fn compact_path(path: &Path) -> String {
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from)
        && let Ok(rest) = path.strip_prefix(&home)
    {
        if rest.as_os_str().is_empty() {
            return "~".to_string();
        }
        return format!("~/{}", rest.display());
    }

    path.display().to_string()
}

fn truncate_line(value: &str, limit: usize) -> String {
    let first_line = value.lines().next().unwrap_or(value);
    let count = first_line.chars().count();
    if count <= limit {
        first_line.to_string()
    } else {
        format!("{}...", first_line.chars().take(limit).collect::<String>())
    }
}

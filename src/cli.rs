use crate::agent::{Agent, AgentEvent, AgentObserver};
use crate::ollama::OllamaClient;
use crate::thinking::ThinkingIndicator;
use crate::tools::{ToolContext, ToolDispatcher};
use crate::ui;
use anyhow::{Context, Result};
use clap::Parser;
use std::io::{self, Write};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(name = "codewright")]
#[command(about = "A local Rust coding agent powered by Ollama")]
pub struct Cli {
    #[arg(long, default_value = "qwen2.5-coder")]
    pub model: String,

    #[arg(long, default_value = "http://localhost:11434")]
    pub ollama_url: String,

    #[arg(long, default_value = ".")]
    pub cwd: PathBuf,

    #[arg(long)]
    pub auto_approve: bool,

    #[arg(long)]
    pub dry_run: bool,

    /// Allow file tools and /cwd to access paths outside the startup workspace.
    #[arg(long)]
    pub yolo: bool,

    #[arg(long, default_value_t = 20)]
    pub max_iterations: usize,

    #[arg(long, default_value_t = 0.2)]
    pub temperature: f32,
}

pub fn run(args: Cli) -> Result<()> {
    let context = if args.yolo {
        ToolContext::yolo(&args.cwd, args.auto_approve, args.dry_run)
    } else {
        ToolContext::new(&args.cwd, args.auto_approve, args.dry_run)
    }
    .with_context(|| format!("failed to initialize workspace at {}", args.cwd.display()))?;
    let tools = ToolDispatcher::new(context);
    let ollama = OllamaClient::new(&args.ollama_url, &args.model, args.temperature)?;
    let mut agent = Agent::new(ollama, tools, args.max_iterations);

    ui::print_banner(
        agent.model().model(),
        agent.model().base_url(),
        agent.tools().context().current_dir(),
        agent.tools().context().is_yolo(),
        args.auto_approve,
        args.dry_run,
    );

    let stdin = io::stdin();
    loop {
        print!(
            "{}",
            ui::prompt(
                agent.tools().context().current_dir(),
                agent.tools().context().is_yolo()
            )
        );
        io::stdout().flush().context("failed to flush prompt")?;

        let mut line = String::new();
        let bytes = stdin
            .read_line(&mut line)
            .context("failed to read terminal input")?;
        if bytes == 0 {
            println!();
            break;
        }

        let input = line.trim();
        if input.is_empty() {
            continue;
        }

        if input.starts_with('/') {
            if handle_slash_command(input, &mut agent)? {
                break;
            }
            continue;
        }

        let mut observer = TerminalObserver::new();
        match agent.run_task_with_observer(input, &mut observer) {
            Ok(message) => ui::print_assistant(&message),
            Err(error) => ui::print_error(&format!("agent error: {error:#}")),
        }
    }

    Ok(())
}

fn handle_slash_command(input: &str, agent: &mut Agent<OllamaClient>) -> Result<bool> {
    let mut parts = input.splitn(2, char::is_whitespace);
    let command = parts.next().unwrap_or_default();
    let rest = parts.next().unwrap_or_default().trim();

    match command {
        "/help" => {
            println!("{}", ui::help_text());
        }
        "/exit" => return Ok(true),
        "/clear" => {
            agent.clear_conversation();
            ui::print_info("conversation cleared");
        }
        "/cwd" => {
            if rest.is_empty() {
                ui::print_info(&agent.tools().context().current_dir().display().to_string());
            } else {
                let result = agent.tools_mut().execute(
                    "change_dir",
                    serde_json::json!({
                        "path": rest
                    }),
                );
                print_tool_result(result);
            }
        }
        "/model" => {
            if rest.is_empty() {
                ui::print_info(agent.model().model());
            } else {
                agent.model_mut().set_model(rest);
                ui::print_info(&format!("model set to {rest}"));
            }
        }
        "/tools" => println!("{}", agent.tools().tool_definitions()),
        "/context" => {
            let result = agent
                .tools_mut()
                .execute("summarize_project", serde_json::json!({}));
            print_tool_result(result);
        }
        _ => ui::print_warning(&format!("unknown slash command: {command}")),
    }

    Ok(false)
}

fn print_tool_result(result: crate::types::ToolResult) {
    match (result.ok, result.output, result.error) {
        (true, Some(output), _) => ui::print_tool_output(&output),
        (true, None, _) => ui::print_info("ok"),
        (false, _, Some(error)) => ui::print_error(&error),
        (false, _, None) => ui::print_error("tool failed"),
    }
}

struct TerminalObserver {
    thinking: ThinkingIndicator,
}

impl TerminalObserver {
    fn new() -> Self {
        Self {
            thinking: ThinkingIndicator::new(),
        }
    }
}

impl AgentObserver for TerminalObserver {
    fn on_event(&mut self, event: AgentEvent<'_>) {
        match event {
            AgentEvent::ModelRequest { .. } => self.thinking.start(),
            AgentEvent::ModelResponse { .. } => self.thinking.stop(),
            AgentEvent::ToolCall { tool, .. } => ui::print_tool_start(tool),
            AgentEvent::ToolResult {
                tool, ok, error, ..
            } => ui::print_tool_finish(tool, ok, error),
            AgentEvent::InvalidJson { .. } => {
                ui::print_warning("model returned invalid JSON; retrying");
            }
            AgentEvent::ValidationRequired { .. } => {
                ui::print_warning(
                    "validation requested; requiring a successful run_shell before final",
                );
            }
            AgentEvent::Final { .. } => self.thinking.stop(),
        }
    }
}

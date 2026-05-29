use crate::tools::ToolDispatcher;
use crate::types::{AgentResponse, Message, ToolResult, parse_agent_response};
use anyhow::{Result, bail};
use serde_json::json;

pub trait ModelClient {
    fn chat(&mut self, messages: &[Message]) -> Result<String>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentEvent<'a> {
    ModelRequest {
        iteration: usize,
    },
    ModelResponse {
        iteration: usize,
    },
    ToolCall {
        iteration: usize,
        tool: &'a str,
    },
    ToolResult {
        iteration: usize,
        tool: &'a str,
        ok: bool,
        error: Option<&'a str>,
    },
    InvalidJson {
        iteration: usize,
    },
    ValidationRequired {
        iteration: usize,
    },
    Final {
        iteration: usize,
    },
}

pub trait AgentObserver {
    fn on_event(&mut self, _event: AgentEvent<'_>) {}
}

struct NoopObserver;

impl AgentObserver for NoopObserver {}

pub struct Agent<M> {
    model: M,
    tools: ToolDispatcher,
    conversation: Vec<Message>,
    max_iterations: usize,
}

impl<M: ModelClient> Agent<M> {
    pub fn new(model: M, tools: ToolDispatcher, max_iterations: usize) -> Self {
        Self {
            model,
            tools,
            conversation: Vec::new(),
            max_iterations,
        }
    }

    pub fn run_task(&mut self, request: &str) -> Result<String> {
        let mut observer = NoopObserver;
        self.run_task_with_observer(request, &mut observer)
    }

    pub fn run_task_with_observer(
        &mut self,
        request: &str,
        observer: &mut impl AgentObserver,
    ) -> Result<String> {
        self.conversation.push(Message::user(request));
        let requires_shell_validation = requires_shell_validation(request);
        let requires_modification = requires_modification(request);
        let mut successful_shell_validation = false;
        let mut successful_modification = false;
        let mut validation_correction_sent = false;
        let mut modification_correction_sent = false;

        for iteration in 1..=self.max_iterations {
            let mut messages = vec![Message::system(self.tools.system_prompt())];
            messages.extend(self.conversation.clone());

            observer.on_event(AgentEvent::ModelRequest { iteration });
            let model_result = self.model.chat(&messages);
            observer.on_event(AgentEvent::ModelResponse { iteration });
            let model_content = model_result?;

            match parse_agent_response(&model_content) {
                Ok(AgentResponse::Final { message }) => {
                    if requires_modification && !successful_modification {
                        self.conversation.push(Message::assistant(model_content));
                        let correction = if modification_correction_sent {
                            "You still have not completed a successful file/project change. Inspect the failed tool result, use read_file/list_dir if needed, then call an appropriate modifying tool such as write_file, edit_file, replace_line, create_dir, delete_file, or create_next_app. Only return final after a modifying tool returns ok=true."
                        } else {
                            "You cannot return a final answer yet. The user asked you to create or change files, but no modifying tool has succeeded for this task. Inspect any failed tool result, repair the tool arguments, and only return final after a modifying tool returns ok=true."
                        };
                        modification_correction_sent = true;
                        self.conversation.push(Message::user(correction));
                        continue;
                    }

                    if requires_shell_validation && !successful_shell_validation {
                        self.conversation.push(Message::assistant(model_content));
                        observer.on_event(AgentEvent::ValidationRequired { iteration });
                        let correction = if validation_correction_sent {
                            "You still have not run a successful validation command. Call run_shell with the requested run/build/test command, inspect the result, fix failures, and only return final after run_shell returns ok=true."
                        } else {
                            "You cannot return a final answer yet. The user asked you to run/build/validate something, but no run_shell command has succeeded for this task. Call run_shell, inspect stdout/stderr/exit_code, fix any failures, and only return final after run_shell returns ok=true."
                        };
                        validation_correction_sent = true;
                        self.conversation.push(Message::user(correction));
                        continue;
                    }

                    self.conversation.push(Message::assistant(model_content));
                    observer.on_event(AgentEvent::Final { iteration });
                    return Ok(message);
                }
                Ok(AgentResponse::ToolCall { tool, args }) => {
                    self.conversation
                        .push(Message::assistant(model_content.clone()));
                    observer.on_event(AgentEvent::ToolCall {
                        iteration,
                        tool: &tool,
                    });
                    let result = self.tools.execute(&tool, args);
                    let ok = result.ok;
                    if ok && is_modifying_tool(&tool) {
                        successful_modification = true;
                    }
                    if tool == "run_shell" && ok {
                        successful_shell_validation = true;
                    }
                    let error = result.error.as_deref();
                    observer.on_event(AgentEvent::ToolResult {
                        iteration,
                        tool: &tool,
                        ok,
                        error,
                    });
                    self.append_tool_result(&tool, result)?;
                }
                Err(_) => {
                    self.conversation.push(Message::assistant(model_content));
                    observer.on_event(AgentEvent::InvalidJson { iteration });
                    self.conversation.push(Message::user(
                        "Invalid format. You must respond with valid JSON only.",
                    ));
                }
            }
        }

        bail!(
            "agent stopped after reaching the max iteration limit ({})",
            self.max_iterations
        )
    }

    pub fn clear_conversation(&mut self) {
        self.conversation.clear();
    }

    pub fn conversation(&self) -> &[Message] {
        &self.conversation
    }

    pub fn tools(&self) -> &ToolDispatcher {
        &self.tools
    }

    pub fn tools_mut(&mut self) -> &mut ToolDispatcher {
        &mut self.tools
    }

    pub fn model(&self) -> &M {
        &self.model
    }

    pub fn model_mut(&mut self) -> &mut M {
        &mut self.model
    }

    fn append_tool_result(&mut self, tool: &str, result: ToolResult) -> Result<()> {
        let content = serde_json::to_string(&json!({
            "tool": tool,
            "result": result,
        }))?;
        self.conversation.push(Message::tool(content));
        Ok(())
    }
}

fn requires_shell_validation(request: &str) -> bool {
    let request = request.to_ascii_lowercase();
    if request.starts_with("run ")
        || request.starts_with("build ")
        || request.starts_with("test ")
        || request.starts_with("validate ")
        || request.starts_with("verify ")
    {
        return true;
    }
    [
        " run ",
        " run.",
        " run,",
        " run it",
        "run the",
        "build",
        "test",
        "lint",
        "validate",
        "verify",
        "fix any errors",
        "keep fixing",
        "until it succeeds",
        "report the output",
        "show the output",
        "next.js",
        "next app",
        "next-app",
    ]
    .iter()
    .any(|needle| request.contains(needle))
}

fn requires_modification(request: &str) -> bool {
    let request = request.to_ascii_lowercase();
    [
        "create ", "change ", "edit ", "write ", "make ", "build a", "add ", "delete ", "remove ",
        "fix ", "adjust ", "replace ",
    ]
    .iter()
    .any(|needle| request.contains(needle))
}

fn is_modifying_tool(tool: &str) -> bool {
    matches!(
        tool,
        "create_dir"
            | "write_file"
            | "edit_file"
            | "replace_line"
            | "delete_file"
            | "create_next_app"
    )
}

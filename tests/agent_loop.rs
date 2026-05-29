use anyhow::{Result, bail};
use codewright::agent::{Agent, AgentEvent, AgentObserver, ModelClient};
use codewright::tools::{ToolContext, ToolDispatcher};
use codewright::types::Message;
use std::collections::VecDeque;
use std::fs;
use tempfile::tempdir;

struct MockModel {
    responses: VecDeque<String>,
}

impl MockModel {
    fn new(responses: impl IntoIterator<Item = &'static str>) -> Self {
        Self {
            responses: responses.into_iter().map(str::to_string).collect(),
        }
    }
}

impl ModelClient for MockModel {
    fn chat(&mut self, _messages: &[Message]) -> Result<String> {
        let Some(response) = self.responses.pop_front() else {
            bail!("mock model has no more responses");
        };
        Ok(response)
    }
}

#[derive(Default)]
struct RecordingObserver {
    events: Vec<String>,
}

impl AgentObserver for RecordingObserver {
    fn on_event(&mut self, event: AgentEvent<'_>) {
        match event {
            AgentEvent::ModelRequest { iteration } => {
                self.events.push(format!("model_request:{iteration}"));
            }
            AgentEvent::ModelResponse { iteration } => {
                self.events.push(format!("model_response:{iteration}"));
            }
            AgentEvent::ToolCall { iteration, tool } => {
                self.events.push(format!("tool_call:{iteration}:{tool}"));
            }
            AgentEvent::ToolResult {
                iteration,
                tool,
                ok,
                ..
            } => {
                self.events
                    .push(format!("tool_result:{iteration}:{tool}:{ok}"));
            }
            AgentEvent::InvalidJson { iteration } => {
                self.events.push(format!("invalid_json:{iteration}"));
            }
            AgentEvent::ValidationRequired { iteration } => {
                self.events.push(format!("validation_required:{iteration}"));
            }
            AgentEvent::Final { iteration } => {
                self.events.push(format!("final:{iteration}"));
            }
        }
    }
}

#[test]
fn final_is_rejected_until_requested_shell_validation_succeeds() {
    let root = tempdir().unwrap();
    let context = ToolContext::new(root.path(), true, false).unwrap();
    let tools = ToolDispatcher::new(context);
    let model = MockModel::new([
        r#"{"type":"final","message":"done without running"}"#,
        r#"{"type":"tool_call","tool":"run_shell","args":{"command":"python3 --version"}}"#,
        r#"{"type":"final","message":"validated"}"#,
    ]);
    let mut agent = Agent::new(model, tools, 5);
    let mut observer = RecordingObserver::default();

    let final_message = agent
        .run_task_with_observer("run python3 --version", &mut observer)
        .unwrap();

    assert_eq!(final_message, "validated");
    assert!(
        observer
            .events
            .iter()
            .any(|event| event == "validation_required:1")
    );
    assert!(
        agent
            .conversation()
            .iter()
            .any(|message| message.role == "tool" && message.content.contains("Python"))
    );
}

#[test]
fn final_is_rejected_until_requested_modification_succeeds() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("file.txt"), "old\n").unwrap();
    let context = ToolContext::new(root.path(), true, false).unwrap();
    let tools = ToolDispatcher::new(context);
    let model = MockModel::new([
        r#"{"type":"final","message":"done without editing"}"#,
        r#"{"type":"tool_call","tool":"replace_line","args":{"path":"file.txt","find":"old","replacement":"new"}}"#,
        r#"{"type":"final","message":"edited"}"#,
    ]);
    let mut agent = Agent::new(model, tools, 5);

    let final_message = agent.run_task("change file.txt from old to new").unwrap();

    assert_eq!(final_message, "edited");
    assert_eq!(
        fs::read_to_string(root.path().join("file.txt")).unwrap(),
        "new\n"
    );
}

#[test]
fn mocked_model_can_request_tool_and_stop_on_final() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("hello.txt"), "hello agent").unwrap();
    let context = ToolContext::new(root.path(), true, false).unwrap();
    let tools = ToolDispatcher::new(context);
    let model = MockModel::new([
        r#"{"type":"tool_call","tool":"read_file","args":{"path":"hello.txt"}}"#,
        r#"{"type":"final","message":"read the file"}"#,
    ]);
    let mut agent = Agent::new(model, tools, 5);

    let final_message = agent.run_task("read hello.txt").unwrap();

    assert_eq!(final_message, "read the file");
    assert!(
        agent
            .conversation()
            .iter()
            .any(|message| { message.role == "tool" && message.content.contains("hello agent") })
    );
}

#[test]
fn loop_stops_at_max_iterations() {
    let root = tempdir().unwrap();
    let context = ToolContext::new(root.path(), true, false).unwrap();
    let tools = ToolDispatcher::new(context);
    let model = MockModel::new([
        r#"{"type":"tool_call","tool":"current_dir","args":{}}"#,
        r#"{"type":"tool_call","tool":"current_dir","args":{}}"#,
    ]);
    let mut agent = Agent::new(model, tools, 1);

    let error = agent.run_task("loop").unwrap_err();

    assert!(error.to_string().contains("max iteration"));
}

#[test]
fn observer_receives_model_tool_and_final_events() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("hello.txt"), "hello agent").unwrap();
    let context = ToolContext::new(root.path(), true, false).unwrap();
    let tools = ToolDispatcher::new(context);
    let model = MockModel::new([
        r#"{"type":"tool_call","tool":"read_file","args":{"path":"hello.txt"}}"#,
        r#"{"type":"final","message":"done"}"#,
    ]);
    let mut agent = Agent::new(model, tools, 5);
    let mut observer = RecordingObserver::default();

    let final_message = agent
        .run_task_with_observer("read hello.txt", &mut observer)
        .unwrap();

    assert_eq!(final_message, "done");
    assert_eq!(
        observer.events,
        [
            "model_request:1",
            "model_response:1",
            "tool_call:1:read_file",
            "tool_result:1:read_file:true",
            "model_request:2",
            "model_response:2",
            "final:2",
        ]
    );
}

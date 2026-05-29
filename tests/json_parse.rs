use codewright::types::{AgentResponse, parse_agent_response};

#[test]
fn valid_final_response_parses() {
    let parsed = parse_agent_response(r#"{"type":"final","message":"done"}"#).unwrap();

    assert_eq!(
        parsed,
        AgentResponse::Final {
            message: "done".to_string()
        }
    );
}

#[test]
fn valid_tool_call_parses() {
    let parsed = parse_agent_response(
        r#"{"type":"tool_call","tool":"read_file","args":{"path":"README.md"}}"#,
    )
    .unwrap();

    match parsed {
        AgentResponse::ToolCall { tool, args } => {
            assert_eq!(tool, "read_file");
            assert_eq!(args["path"], "README.md");
        }
        AgentResponse::Final { .. } => panic!("expected tool call"),
    }
}

#[test]
fn invalid_json_is_handled() {
    let error = parse_agent_response("not json").unwrap_err();

    assert!(error.is_syntax());
}

#[test]
fn unknown_response_type_is_handled() {
    let error = parse_agent_response(r#"{"type":"other","message":"no"}"#).unwrap_err();

    assert!(error.to_string().contains("unknown variant"));
}

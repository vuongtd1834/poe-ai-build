//! Edge cases of the stream-json line parser: unknown types, malformed input, retry categories,
//! rate-limit statuses, multi-tool assistant turns, and the init fields the gate reads.

use pob_ai::llm::stream_json_parser::{parse_line, StreamEvent};

#[test]
fn unknown_types_and_subtypes_are_ignored() {
    for line in [
        r#"{"type":"hook_started","hook":"x"}"#,
        r#"{"type":"system","subtype":"hook_response"}"#,
        r#"{"type":"stream_event","event":{}}"#,
        r#"{"type":"user","message":{"content":"hi"}}"#,
        r#"{}"#,
        r#"[1,2,3]"#,
        r#"null"#,
    ] {
        assert_eq!(parse_line(line), Ok(StreamEvent::Other), "line: {line}");
    }
}

#[test]
fn malformed_json_is_an_error_not_a_panic() {
    for line in [
        "",
        "{",
        "{\"type\":",
        "not json",
        "{\"type\":\"result\"} trailing",
    ] {
        let err = parse_line(line).expect_err(line);
        assert!(err.starts_with("bad stream-json line"), "{err}");
    }
}

#[test]
fn api_retry_keeps_its_category_and_defaults_to_empty() {
    assert_eq!(
        parse_line(r#"{"type":"system","subtype":"api_retry","error":"server_error"}"#),
        Ok(StreamEvent::ApiRetry {
            error: "server_error".into()
        })
    );
    assert_eq!(
        parse_line(r#"{"type":"system","subtype":"api_retry"}"#),
        Ok(StreamEvent::ApiRetry {
            error: String::new()
        })
    );
}

#[test]
fn rate_limit_allowed_and_allowed_warning_are_ignored() {
    for status in ["allowed", "allowed_warning"] {
        let line =
            format!(r#"{{"type":"rate_limit_event","rate_limit_info":{{"status":"{status}"}}}}"#);
        assert_eq!(parse_line(&line), Ok(StreamEvent::Other), "{status}");
    }
    assert_eq!(
        parse_line(r#"{"type":"rate_limit_event"}"#),
        Ok(StreamEvent::Other),
        "missing info is not a limit"
    );
}

#[test]
fn rate_limit_rejected_is_reported_with_its_status() {
    assert_eq!(
        parse_line(r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected"}}"#),
        Ok(StreamEvent::RateLimited {
            status: "rejected".into()
        })
    );
}

#[test]
fn assistant_turn_collects_every_tool_use_block_in_order() {
    let line = r#"{"type":"assistant","message":{"content":[
        {"type":"text","text":"thinking"},
        {"type":"tool_use","name":"mcp__pob-ai__get_details","input":{}},
        {"type":"tool_use","name":"mcp__pob-ai__submit_shortlist","input":{"combo_ids":["a"]}},
        {"type":"thinking","thinking":"..."}
    ]}}"#;
    assert_eq!(
        parse_line(line),
        Ok(StreamEvent::Assistant {
            tool_calls: vec![
                "mcp__pob-ai__get_details".into(),
                "mcp__pob-ai__submit_shortlist".into()
            ]
        })
    );
}

#[test]
fn assistant_text_only_or_missing_content_has_no_tool_calls() {
    assert_eq!(
        parse_line(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"x"}]}}"#),
        Ok(StreamEvent::Assistant { tool_calls: vec![] })
    );
    assert_eq!(
        parse_line(r#"{"type":"assistant"}"#),
        Ok(StreamEvent::Assistant { tool_calls: vec![] })
    );
}

#[test]
fn tool_use_without_name_yields_an_empty_name_not_a_crash() {
    assert_eq!(
        parse_line(r#"{"type":"assistant","message":{"content":[{"type":"tool_use"}]}}"#),
        Ok(StreamEvent::Assistant {
            tool_calls: vec![String::new()]
        })
    );
}

#[test]
fn result_without_is_error_counts_as_error() {
    // Missing `is_error` must not read as success.
    match parse_line(r#"{"type":"result","subtype":"success","num_turns":2}"#).unwrap() {
        StreamEvent::Result { is_error, .. } => assert!(is_error),
        other => panic!("{other:?}"),
    }
}

#[test]
fn result_fields_are_read() {
    let line = r#"{"type":"result","subtype":"error_max_turns","is_error":true,"num_turns":9,"result":"stopped"}"#;
    assert_eq!(
        parse_line(line),
        Ok(StreamEvent::Result {
            is_error: true,
            subtype: "error_max_turns".into(),
            turns: 9,
            text: "stopped".into(),
        })
    );
}

#[test]
fn init_reads_mcp_errors_and_accepts_tool_objects() {
    let ok = r#"{"type":"system","subtype":"init","tools":[{"name":"mcp__pob-ai__submit_shortlist"}],
        "mcp_servers":[{"name":"pob-ai","status":"connected"}],"mcp_server_errors":[],
        "plugins":[],"skills":[],"slash_commands":[],"permissionMode":"dontAsk"}"#;
    match parse_line(ok).unwrap() {
        StreamEvent::Init(i) => {
            assert_eq!(i.tools, vec!["mcp__pob-ai__submit_shortlist"]);
            assert!(!i.has_mcp_errors);
            assert_eq!(i.permission_mode, "dontAsk");
        }
        other => panic!("{other:?}"),
    }
    let errs = r#"{"type":"system","subtype":"init","mcp_server_errors":["boom"]}"#;
    match parse_line(errs).unwrap() {
        StreamEvent::Init(i) => assert!(i.has_mcp_errors),
        other => panic!("{other:?}"),
    }
}

#[test]
fn init_missing_fields_default_to_empty_so_the_gate_fails_closed() {
    use pob_ai::llm::isolation_init_check::check_init;
    let bare = match parse_line(r#"{"type":"system","subtype":"init"}"#).unwrap() {
        StreamEvent::Init(i) => i,
        other => panic!("{other:?}"),
    };
    assert_eq!(bare.permission_mode, "");
    assert!(check_init(&bare, &["submit_shortlist"]).is_err());
}

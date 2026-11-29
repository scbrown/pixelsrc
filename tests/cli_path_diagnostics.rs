//! Invalid path diagnostics reach command-line and agent consumers.
use std::process::Command;

#[test]
fn invalid_path_is_an_error_with_parser_cause() {
    for path in ["M2,13 C2,2 13,2 13,13 Z", "M0,0 L5", ""] {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("invalid.pxl");
        let text = format!(
            r##"{{"type":"sprite","name":"curve","size":[16,16],"palette":{{"b":"#0000ff"}},"regions":{{"b":{{"path":{}}}}}}}"##,
            serde_json::to_string(path).unwrap()
        );
        std::fs::write(&input, &text).unwrap();
        let output =
            Command::new(env!("CARGO_BIN_EXE_pxl")).arg("validate").arg(&input).output().unwrap();
        let message = String::from_utf8_lossy(&output.stdout).to_string()
            + &String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{message}");
        let cause = pixelsrc::path::parse_path(path).unwrap_err().to_string();
        assert!(message.contains(&cause), "{message}");
        assert!(message.contains("M/m, L/l, H/h, V/v, Z/z"), "{message}");
        let result = pixelsrc::lsp_agent_client::LspAgentClient::new().verify_content(&text);
        assert!(!result.valid);
        assert!(result.errors.iter().any(|error| error.message.contains(&cause)));
    }
}

#[test]
fn nested_paths_are_checked_without_canvas_dimensions() {
    for field in ["base", "union", "subtract", "intersect"] {
        let nested = serde_json::json!({"path":"M0,0 C1,1 2,2 3,3"});
        let value = if field == "base" { nested } else { serde_json::json!([nested]) };
        let text = serde_json::json!({"type":"sprite","name":"nested","palette":{"b":"#0000ff"},"regions":{"b":{field:value}}}).to_string();
        let mut validator = pixelsrc::validate::Validator::new();
        validator.validate_line(1, &text);
        let issue = validator
            .issues()
            .iter()
            .find(|issue| issue.issue_type == pixelsrc::validate::IssueType::InvalidPath)
            .expect("nested path error");
        assert_eq!(issue.severity, pixelsrc::validate::Severity::Error);
        assert!(issue.message.contains("unknown command 'C'"));
        #[cfg(feature = "lsp")]
        {
            let diagnostic = pixelsrc::lsp::PixelsrcLanguageServer::issue_to_diagnostic(issue);
            assert_eq!(diagnostic.severity, Some(tower_lsp::lsp_types::DiagnosticSeverity::ERROR));
            assert_eq!(diagnostic.message, issue.message);
        }
    }
}

#[test]
fn supported_paths_remain_valid_and_empty_geometry_still_warns() {
    for region in
        [serde_json::json!({"path":"M0,0 L3,0 V3 H0 Z"}), serde_json::json!({"points":[]})]
    {
        let text = serde_json::json!({"type":"sprite","name":"valid","size":[4,4],"palette":{"b":"#0000ff"},"regions":{"b":region}}).to_string();
        let mut validator = pixelsrc::validate::Validator::new();
        validator.validate_line(1, &text);
        assert!(validator
            .issues()
            .iter()
            .all(|issue| issue.severity != pixelsrc::validate::Severity::Error));
        if text.contains("points") {
            assert!(validator
                .issues()
                .iter()
                .any(|issue| issue.issue_type == pixelsrc::validate::IssueType::EmptyRegion));
        }
    }
}

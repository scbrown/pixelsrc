//! Extract command implementation.
use super::{EXIT_ERROR, EXIT_SUCCESS};
use crate::registry::{closure_text, ObjectRegistry};
use std::path::Path;
use std::process::ExitCode;

pub fn run_extract(input: &Path, name: &str, json: bool) -> ExitCode {
    let result = (|| {
        let text = std::fs::read_to_string(input).map_err(|e| e.to_string())?;
        let mut registry = ObjectRegistry::new();
        registry.load(&text, input)?;
        let closure = registry.closure(name)?;
        if json {
            serde_json::to_string_pretty(&closure)
                .map(|s| format!("{}\n", s))
                .map_err(|e| e.to_string())
        } else {
            Ok(closure_text(&closure))
        }
    })();
    match result {
        Ok(text) => {
            print!("{}", text);
            ExitCode::from(EXIT_SUCCESS)
        }
        Err(error) => {
            eprintln!("Error: {}", error);
            ExitCode::from(EXIT_ERROR)
        }
    }
}

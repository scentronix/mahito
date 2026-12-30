//! The line between Mahito's command line and its add-in inside Fusion.
//!
//! The add-in listens on a local port and writes where, with a token, into a file only its owner
//! can read. A request is one line of JSON and so is its answer, and then the connection closes.

mod client;
mod server;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use serde_json::{Value as Json, json};

pub use client::{Endpoint, Request, send};
pub use server::Server;

/// The version of what the two sides say to each other. Each refuses another one.
pub const PROTOCOL: u32 = 2;

/// Mahito's own folder: `MAHITO_HOME`, or `~/.mahito`.
pub fn home() -> PathBuf {
    let named = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
    match named("MAHITO_HOME") {
        Some(home) => home.into(),
        None => PathBuf::from(named("HOME").or_else(|| named("USERPROFILE")).unwrap_or_default()).join(".mahito"),
    }
}

/// Why a command did not do what was asked.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub code: String,
    pub message: String,
    pub hint: Option<String>,
    /// The same command may work a moment later.
    pub retryable: bool,
    /// Whatever else is known, by name: `line`, `member`, `logs`, ...
    pub details: Box<Json>,
}

impl Failure {
    pub fn new(code: &str, message: impl Into<String>) -> Failure {
        Failure {
            code: code.to_owned(),
            message: message.into(),
            hint: None,
            retryable: matches!(code, "BUSY" | "USER_BUSY" | "UNRESPONSIVE" | "NOT_RUNNING"),
            details: Box::default(),
        }
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Failure {
        self.hint = Some(hint.into());
        self
    }

    pub fn details(mut self, details: Json) -> Failure {
        self.details = Box::new(details);
        self
    }

    pub fn to_json(&self) -> Json {
        let mut out = json!({ "code": self.code, "message": self.message });
        if let Some(hint) = &self.hint {
            out["hint"] = json!(hint);
        }
        if self.retryable {
            out["retryable"] = json!(true);
        }
        if !self.details.is_null() {
            out["details"] = (*self.details).clone();
        }
        out
    }

    /// An error as the add-in or a script's outcome tells it. What has no field of its own here
    /// becomes part of the details.
    pub fn from_json(error: &Json) -> Failure {
        let text = |key: &str| error[key].as_str().map(str::to_owned);
        let mut failure = Failure::new(
            error["code"].as_str().unwrap_or("INTERNAL"),
            text("message").unwrap_or_else(|| "There was an error, and nothing said which.".to_owned()),
        );
        failure.hint = text("hint");
        failure.retryable |= error["retryable"] == true;
        *failure.details = error["details"].clone();
        for (key, value) in error.as_object().into_iter().flatten() {
            if !["code", "message", "hint", "retryable", "details"].contains(&key.as_str()) {
                failure.details[key] = value.clone();
            }
        }
        failure
    }
}

impl From<mahito_script::Failure> for Failure {
    fn from(failure: mahito_script::Failure) -> Failure {
        Failure::from_json(&failure.to_json())
    }
}

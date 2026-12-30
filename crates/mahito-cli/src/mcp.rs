//! `ma mcp`: Mahito as an MCP server on standard input and output.
//!
//! Four tools, however many commands there are: `run` for scripts, `call` for every other
//! command, `guide` for the documentation and `status`. Capabilities, the project folder and the
//! default session are fixed when the server starts; no tool can widen them.

use std::io::{BufRead, Write};
use std::process::ExitCode;

use mahito_spec::COMMANDS;
use serde_json::{Map, Value as Json, json};

use crate::Settings;
use crate::client::Failure;

const INSTRUCTIONS: &str = "Mahito works in the Autodesk Fusion that is running on the user's machine. \
Call `guide` (topic `start`, then `scripting`) before writing a first script: scripts are JavaScript against \
Fusion's object model, lengths are centimetres, and each `run` is one undo step that rolls back if it fails. \
`status` shows what is open. `call` with `inspect` reads the design, `describe` looks up Fusion's API, `preview` captures the viewport.";

/// The MCP protocol version answered when the client names none we know.
const PROTOCOL_VERSION: &str = "2025-06-18";

pub fn serve(settings: Settings) -> ExitCode {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let answer = match serde_json::from_str::<Json>(&line) {
            Ok(message) => handle(&settings, &message),
            Err(error) => Some(json!({
                "jsonrpc": "2.0", "id": null,
                "error": { "code": -32700, "message": format!("Parse error: {error}") },
            })),
        };
        if let Some(answer) = answer
            && writeln!(stdout, "{answer}")
                .and_then(|()| stdout.flush())
                .is_err()
        {
            break;
        }
    }
    ExitCode::SUCCESS
}

/// Answers one JSON-RPC message. A notification (no `id`) gets no answer.
fn handle(settings: &Settings, message: &Json) -> Option<Json> {
    let id = message.get("id").filter(|id| !id.is_null())?.clone();
    let method = message["method"].as_str().unwrap_or_default();
    let result = match method {
        "initialize" => {
            let asked = message["params"]["protocolVersion"]
                .as_str()
                .unwrap_or(PROTOCOL_VERSION);
            Ok(json!({
                "protocolVersion": asked,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "mahito", "version": env!("CARGO_PKG_VERSION") },
                "instructions": INSTRUCTIONS,
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools() })),
        "tools/call" => {
            let name = message["params"]["name"].as_str().unwrap_or_default();
            let arguments = message["params"]
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            Ok(call_tool(settings, name, &arguments))
        }
        _ => Err(json!({ "code": -32601, "message": format!("Method not found: {method}") })),
    };
    Some(match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error }),
    })
}

fn tools() -> Json {
    let run = mahito_spec::command("run").expect("the run command is defined");
    let mut run_schema = run.params_schema();
    // The picture comes back as an image either way: the tool asks for it itself.
    if let Some(properties) = run_schema["properties"].as_object_mut() {
        properties.remove("inline");
        properties.insert("session".to_owned(), session_schema());
    }
    let others: Vec<&str> = COMMANDS
        .iter()
        .map(|command| command.name)
        .filter(|name| *name != "run")
        .collect();
    let mut listing = String::new();
    for command in COMMANDS.iter().filter(|command| command.name != "run") {
        listing.push_str(&format!("\n- {}: {}", command.name, command.summary));
    }
    let topics: Vec<&str> = mahito_spec::TOPICS.iter().map(|topic| topic.name).collect();
    json!([
        {
            "name": "run",
            "description": format!(
                "{} {} Read the `scripting` guide before the first script.",
                run.summary,
                run.details.split_whitespace().collect::<Vec<_>>().join(" ")
            ),
            "inputSchema": run_schema,
        },
        {
            "name": "call",
            "description": format!(
                "Run one of Mahito's other commands. `guide` with topic `commands` has each one's parameters.{listing}"
            ),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "command": { "type": "string", "enum": others, "description": "The command to run." },
                    "params": { "type": "object", "description": "The command's parameters." },
                    "session": session_schema(),
                },
                "required": ["command"],
                "additionalProperties": false,
            },
        },
        {
            "name": "guide",
            "description": "Mahito's built-in documentation. Read `start` first, then `scripting` before writing a script; `recipes` has working scripts for common modelling work.",
            "inputSchema": {
                "type": "object",
                "properties": { "topic": { "type": "string", "enum": topics, "description": "The guide to read. Default: start." } },
                "additionalProperties": false,
            },
        },
        {
            "name": "status",
            "description": "Whether Fusion is reachable, which documents and sessions are open, and whether it is busy. Answers even while Fusion is busy.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
        },
    ])
}

fn session_schema() -> Json {
    json!({
        "type": "string",
        "description": "The session to work in: a name for one open document. Default: the document in front.",
    })
}

/// Runs a tool and returns MCP's `CallToolResult`.
fn call_tool(settings: &Settings, name: &str, arguments: &Json) -> Json {
    match run_tool(settings, name, arguments) {
        Ok(Reply::Text(text)) => json!({ "content": [{ "type": "text", "text": text }] }),
        Ok(Reply::Result(mut result)) => {
            let images = take_images(&mut result);
            let mut content = vec![
                json!({ "type": "text", "text": serde_json::to_string_pretty(&result).unwrap_or_default() }),
            ];
            for image in images {
                content.push(json!({ "type": "image", "data": image, "mimeType": "image/png" }));
            }
            json!({ "content": content })
        }
        Err(failure) => json!({
            "content": [{ "type": "text", "text": serde_json::to_string_pretty(&failure.to_json()).unwrap_or_default() }],
            "isError": true,
        }),
    }
}

enum Reply {
    Text(String),
    Result(Json),
}

fn run_tool(settings: &Settings, name: &str, arguments: &Json) -> Result<Reply, Failure> {
    let empty = Map::new();
    let arguments = arguments.as_object().unwrap_or(&empty);
    let mut settings = settings.clone();
    if let Some(session) = arguments.get("session").and_then(Json::as_str) {
        settings.session = Some(session.to_owned());
    }
    match name {
        "guide" => {
            let topic = arguments
                .get("topic")
                .and_then(Json::as_str)
                .unwrap_or("start");
            mahito_spec::guide(topic).map(Reply::Text).ok_or_else(|| {
                Failure::new("BAD_PARAMS", format!("There is no guide {topic:?}."))
                    .hint(mahito_spec::guide_index())
            })
        }
        "status" => settings.send("status", json!({})).map(Reply::Result),
        "run" => {
            let mut params: Map<String, Json> = arguments.clone();
            params.remove("session");
            if params.get("preview").and_then(Json::as_bool) == Some(true) {
                params.insert("inline".to_owned(), json!(true));
            }
            settings
                .send("run", Json::Object(params))
                .map(Reply::Result)
        }
        "call" => {
            let command = arguments
                .get("command")
                .and_then(Json::as_str)
                .unwrap_or_default();
            if command == "run" {
                return Err(Failure::new(
                    "BAD_PARAMS",
                    "Scripts run through the `run` tool.",
                ));
            }
            let Some(definition) = mahito_spec::command(command) else {
                return Err(Failure::new(
                    "UNKNOWN_COMMAND",
                    format!("There is no command {command:?}."),
                )
                .hint("`guide` with topic `commands` lists them."));
            };
            let mut params = match arguments.get("params") {
                None | Some(Json::Null) => Map::new(),
                Some(Json::Object(params)) => params.clone(),
                Some(_) => {
                    return Err(Failure::new(
                        "BAD_PARAMS",
                        "params is an object of the command's parameters.",
                    ));
                }
            };
            if definition.image && definition.params.iter().any(|param| param.name == "inline") {
                params.insert("inline".to_owned(), json!(true));
            }
            settings
                .send(command, Json::Object(params))
                .map(Reply::Result)
        }
        _ => Err(Failure::new(
            "UNKNOWN_COMMAND",
            format!("There is no tool {name:?}."),
        )),
    }
}

/// Moves pictures out of a result (`image_base64`, at the top or under `preview`), so they
/// travel as images and not as a wall of base64 in the text.
fn take_images(result: &mut Json) -> Vec<String> {
    let mut images = Vec::new();
    let mut take = |value: &mut Json| {
        if let Some(Json::String(image)) = value
            .as_object_mut()
            .and_then(|object| object.remove("image_base64"))
        {
            images.push(image);
        }
    };
    take(result);
    if let Some(preview) = result.get_mut("preview") {
        take(preview);
    }
    images
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(message: Json) -> Option<Json> {
        handle(&Settings::default(), &message)
    }

    #[test]
    fn initialize_echoes_the_protocol_and_names_the_server() {
        let answer = ask(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2024-11-05" } })).unwrap();
        assert_eq!(answer["result"]["protocolVersion"], "2024-11-05");
        assert_eq!(answer["result"]["serverInfo"]["name"], "mahito");
        assert!(answer["result"]["capabilities"]["tools"].is_object());
    }

    #[test]
    fn notifications_get_no_answer() {
        assert!(ask(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none());
    }

    #[test]
    fn four_tools_are_listed_and_none_can_grant_capabilities() {
        let answer = ask(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })).unwrap();
        let tools = answer["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["run", "call", "guide", "status"]);
        let text = answer.to_string();
        for forbidden in ["\"allow\"", "\"project\"", "\"force\""] {
            assert!(
                !text.contains(forbidden),
                "{forbidden} must not be a tool parameter"
            );
        }
        assert!(
            tools[0]["inputSchema"]["properties"]
                .get("inline")
                .is_none()
        );
        assert!(
            tools[1]["inputSchema"]["properties"]["command"]["enum"]
                .as_array()
                .unwrap()
                .contains(&json!("inspect"))
        );
    }

    #[test]
    fn the_guide_tool_works_without_fusion() {
        let answer = ask(json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "guide", "arguments": { "topic": "scripting" } } })).unwrap();
        let text = answer["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.starts_with("# Writing scripts"));
        let answer = ask(json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "guide", "arguments": { "topic": "nope" } } })).unwrap();
        assert_eq!(answer["result"]["isError"], true);
    }

    #[test]
    fn unknown_methods_are_errors_and_pictures_leave_the_text() {
        let answer = ask(json!({ "jsonrpc": "2.0", "id": 5, "method": "resources/list" })).unwrap();
        assert_eq!(answer["error"]["code"], -32601);
        let mut result = json!({ "path": "a.png", "image_base64": "AAAA", "preview": { "path": "b.png", "image_base64": "BBBB" } });
        assert_eq!(take_images(&mut result), ["AAAA", "BBBB"]);
        assert_eq!(
            result,
            json!({ "path": "a.png", "preview": { "path": "b.png" } })
        );
    }
}

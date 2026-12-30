//! `ma mcp`: the same commands as an MCP server on standard input and output.
//!
//! Three tools, however many commands there are: `run` for scripts, `call` for every other command
//! and `guide`. The project folder and the capabilities are settled when the server starts, and no
//! tool can widen them.

use std::io::{BufRead, Write};
use std::path::Path;
use std::process::ExitCode;

use serde_json::{Map, Value as Json, json};

use crate::commands::{COMMANDS, Place, find};
use crate::context::Context;
use crate::{Failure, guide, store};

const PROTOCOL: &str = "2025-06-18";

const INSTRUCTIONS: &str = "Mahito is parametric CAD. It builds designs as documents of its own, with nothing else \
running, and can rebuild them in Autodesk Fusion or work in the Fusion that is open. Read `guide` (topic `start`, then \
`scripting`) before the first script. Scripts are JavaScript against the object model of Fusion's API; lengths are \
centimetres; each `run` is one step that leaves nothing behind if it fails. `in` says where a command works: \
`document` (the default) or `fusion`.";

pub fn serve(context: &Context) -> ExitCode {
    let context = Context { inline: true, ..context.clone() };
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let answer = match serde_json::from_str::<Json>(&line) {
            Ok(message) => handle(&context, &message),
            Err(e) => Some(json!({
                "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": format!("That is not JSON: {e}") },
            })),
        };
        if let Some(answer) = answer
            && writeln!(out, "{answer}").and_then(|()| out.flush()).is_err()
        {
            break;
        }
    }
    ExitCode::SUCCESS
}

/// Answers a message. One without an `id` wants no answer.
fn handle(context: &Context, message: &Json) -> Option<Json> {
    let id = message.get("id").filter(|id| !id.is_null())?;
    let params = &message["params"];
    let result = match message["method"].as_str().unwrap_or_default() {
        "initialize" => json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or(PROTOCOL),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "mahito", "version": env!("CARGO_PKG_VERSION") },
            "instructions": INSTRUCTIONS,
        }),
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools() }),
        "tools/call" => match call(context, params["name"].as_str().unwrap_or_default(), &params["arguments"]) {
            Ok(content) => json!({ "content": content }),
            Err(failure) => {
                json!({ "content": [{ "type": "text", "text": format!("{:#}", failure.to_json()) }], "isError": true })
            }
        },
        other => {
            let error = json!({ "code": -32601, "message": format!("There is no method {other}.") });
            return Some(json!({ "jsonrpc": "2.0", "id": id, "error": error }));
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

/// What every command takes besides its own parameters.
fn common(schema: &mut Json) {
    let own = [
        (
            "in",
            json!({ "type": "string", "enum": ["document", "fusion"], "description": "Where: a document of Mahito's own, or the design open in Fusion. [default: document]" }),
        ),
        (
            "document",
            json!({ "type": "string", "description": "The document's file, inside the project folder. [default: the only one there; for `pull`, the one the design was pushed from]" }),
        ),
        (
            "session",
            json!({ "type": "string", "description": "The session in Fusion: a name for one open document. [default: the one in front]" }),
        ),
    ];
    for (name, about) in own {
        schema["properties"][name] = about;
    }
}

fn tools() -> Json {
    let both = [Place::Document, Place::Fusion];
    let run = COMMANDS.iter().find(|c| c.name == "run").expect("run is in the table");
    let mut run_schema = run.schema(&both);
    common(&mut run_schema);
    let others = || COMMANDS.iter().filter(|c| c.name != "run");
    let listed: String = others()
        .map(|c| {
            let place = match c.places {
                [Place::Document] => "document",
                [Place::Fusion] => "fusion",
                _ => "both",
            };
            format!("\n- {} ({place}): {}", c.name, c.summary)
        })
        .collect();
    let mut call_schema = json!({
        "type": "object",
        "properties": {
            "command": { "type": "string", "enum": others().map(|c| c.name).collect::<Vec<_>>() },
            "params": { "type": "object", "description": "The command's parameters, as `guide` with topic `commands` lists them." },
        },
        "required": ["command"],
        "additionalProperties": false,
    });
    common(&mut call_schema);
    let details = run.details.split_whitespace().collect::<Vec<_>>().join(" ");
    json!([
        { "name": "run", "description": format!("{} {details}", run.summary), "inputSchema": run_schema },
        { "name": "call", "description": format!("Run any other command:{listed}"), "inputSchema": call_schema },
        {
            "name": "guide",
            "description": "How to work with Mahito. Read `start` first, `scripting` before the first script, and `recipes` for scripts that work.",
            "inputSchema": {
                "type": "object",
                "properties": { "topic": { "type": "string", "enum": guide::topics(), "description": "[default: start]" } },
                "additionalProperties": false,
            },
        },
    ])
}

/// Runs a tool and returns the content of its answer.
fn call(context: &Context, tool: &str, arguments: &Json) -> Result<Vec<Json>, Failure> {
    let wrong = |message: &str| Failure::new("BAD_PARAMS", message);
    let mut arguments = match arguments {
        Json::Null => Map::new(),
        Json::Object(map) => map.clone(),
        _ => return Err(wrong("The arguments are an object.")),
    };
    // A pull goes by the design: that there is only one document does not name it.
    let by_design = arguments.get("command") == Some(&json!("pull"));
    let mut text = |name: &str| match arguments.remove(name) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(word)) => Ok(Some(word)),
        Some(_) => Err(wrong(&format!("`{name}` is text."))),
    };
    if tool == "guide" {
        let page = guide::page(&text("topic")?.unwrap_or_else(|| "start".into()))?;
        return Ok(vec![json!({ "type": "text", "text": page })]);
    }
    let place = match text("in")?.as_deref() {
        None | Some("document") => Place::Document,
        Some("fusion") => Place::Fusion,
        Some(_) => return Err(wrong("`in` is document or fusion.")),
    };
    let mut context = context.clone();
    // With its ending, and also the only one there is: either can be a link that leads out.
    let named = text("document")?.map(|name| store::with_ending(Path::new(&name)));
    let only = || {
        let alone = context.document.is_none() && place == Place::Document && !by_design;
        context.document().ok().filter(|_| alone)
    };
    if let Some(document) = named.or_else(only) {
        let path = context.inside(&document.to_string_lossy())?;
        // The ending is added to whatever has none, and that would be a file nobody has checked.
        if store::with_ending(&path) != path {
            let message = format!("{} is a link to {}, which is no document.", document.display(), path.display());
            return Err(Failure::new("BAD_DOCUMENT", message).hint("A document's file ends in .mahito."));
        }
        context.document = Some(path);
    }
    context.session = text("session")?.or(context.session);
    let mut result = match tool {
        "run" => context.perform(place, "run", &arguments)?,
        "call" => {
            let name = text("command")?.ok_or_else(|| wrong("call needs a command."))?;
            if name == "run" {
                return Err(wrong("Scripts go through the run tool."));
            }
            let params = match arguments.remove("params") {
                None | Some(Json::Null) => Map::new(),
                Some(Json::Object(map)) => map,
                Some(_) => return Err(wrong("params is an object.")),
            };
            find(place, &name)?;
            if let Some(extra) = arguments.keys().next() {
                let message = format!("call has no argument '{extra}'. The command's own parameters go into params.");
                return Err(wrong(&message));
            }
            context.perform(place, &name, &params)?
        }
        _ => return Err(Failure::new("UNKNOWN_COMMAND", format!("There is no tool '{tool}'."))),
    };
    let pictures = pictures(&mut result);
    let mut content = vec![json!({ "type": "text", "text": format!("{result:#}") })];
    content.extend(pictures.into_iter().map(|data| json!({ "type": "image", "data": data, "mimeType": "image/png" })));
    Ok(content)
}

/// Takes the pictures out of a result, to travel as pictures and not as a wall of text.
fn pictures(result: &mut Json) -> Vec<Json> {
    let mut found = Vec::new();
    let mut take = |json: Option<&mut Json>| {
        found.extend(json.and_then(Json::as_object_mut).and_then(|map| map.remove("image_base64")));
    };
    take(result.get_mut("preview"));
    take(Some(result));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(method: &str, params: Json) -> Json {
        let context = Context { project: std::env::temp_dir(), ..Context::default() };
        handle(&context, &json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params })).expect("an answer")
    }

    #[test]
    fn a_client_can_say_hello() {
        let hello = ask("initialize", json!({ "protocolVersion": "2024-11-05" }));
        assert_eq!(hello["result"]["protocolVersion"], "2024-11-05");
        assert_eq!(hello["result"]["serverInfo"]["name"], "mahito");
        assert_eq!(ask("resources/list", json!({}))["error"]["code"], -32601);
        assert!(handle(&Context::default(), &json!({ "method": "notifications/initialized" })).is_none());
    }

    #[test]
    fn no_tool_can_widen_what_is_allowed() {
        let tools = ask("tools/list", json!({}))["result"]["tools"].take();
        let names: Vec<&str> = tools.as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).collect();
        assert_eq!(names, ["run", "call", "guide"]);
        for tool in tools.as_array().unwrap() {
            for name in ["allow", "project", "force"] {
                assert!(tool["inputSchema"]["properties"].get(name).is_none(), "{name}");
            }
        }
        for arguments in [
            json!({ "command": "inspect", "allow": ["fs"] }),
            json!({ "command": "inspect", "document": "../elsewhere.mahito" }),
            json!({ "command": "run" }),
            json!({ "command": "cam.post" }),
            // What is not text must not be passed over: it says which design is meant.
            json!({ "command": "inspect", "document": 3 }),
            json!({ "command": "inspect", "in": "fusion", "session": ["a"] }),
            json!({ "command": ["inspect"] }),
        ] {
            let answer = ask("tools/call", json!({ "name": "call", "arguments": arguments }));
            assert_eq!(answer["result"]["isError"], true, "{arguments}");
        }
    }

    #[test]
    fn pictures_leave_the_text() {
        let mut result = json!({ "path": "a", "image_base64": "A", "preview": { "path": "b", "image_base64": "B" } });
        assert_eq!(pictures(&mut result), [json!("B"), json!("A")]);
        assert_eq!(result, json!({ "path": "a", "preview": { "path": "b" } }));
    }
}

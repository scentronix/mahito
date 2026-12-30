//! Mahito's commands, wire protocol and guides.
//!
//! Every command is defined once, in [`COMMANDS`]. The CLI builds its subcommands from that list,
//! the MCP server its tool schemas, and the add-in (which gets the list through the engine module)
//! the functions a script can call as `ma.<name>(...)`.

use serde_json::{Map, Value as Json, json};

/// The wire protocol's version. The add-in refuses a client that speaks another one.
pub const PROTOCOL: u32 = 1;

/// The session a request belongs to when it names none.
pub const DEFAULT_SESSION: &str = "default";

/// The file, under Mahito's home (`~/.mahito`), where the running add-in says how to reach it.
pub const ENDPOINT_FILE: &str = "endpoint.json";

/// The capabilities a run can be granted. The engine's policy defines what each one covers.
pub const CAPABILITIES: &[&str] = &[
    "fs",
    "cloud",
    "text-commands",
    "prefs",
    "addins",
    "ui",
    "net",
    "events",
    "libraries",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Str,
    Int,
    Num,
    Bool,
    /// Several strings: `--what bodies,timeline` on the command line, an array elsewhere.
    List,
    /// Any JSON value.
    Json,
}

#[derive(Clone, Copy, Debug)]
pub struct Param {
    pub name: &'static str,
    pub kind: Kind,
    pub required: bool,
    pub help: &'static str,
    /// The values allowed, when the parameter is a choice.
    pub choices: &'static [&'static str],
    /// The value used when the parameter is left out, as shown in help. The add-in applies it.
    pub default: Option<&'static str>,
    /// Given without a flag on the command line (`ma describe adsk.fusion.Sketch`).
    pub positional: bool,
}

const fn param(name: &'static str, kind: Kind, help: &'static str) -> Param {
    Param {
        name,
        kind,
        required: false,
        help,
        choices: &[],
        default: None,
        positional: false,
    }
}

impl Param {
    const fn required(mut self) -> Self {
        self.required = true;
        self
    }
    const fn positional(mut self) -> Self {
        self.positional = true;
        self
    }
    const fn choices(mut self, choices: &'static [&'static str]) -> Self {
        self.choices = choices;
        self
    }
    const fn default(mut self, value: &'static str) -> Self {
        self.default = Some(value);
        self
    }

    /// The parameter's flag on the command line: `out_path` is `--out-path`.
    pub fn flag(&self) -> String {
        self.name.replace('_', "-")
    }

    fn schema(&self) -> Json {
        let mut schema = match self.kind {
            Kind::Str => json!({ "type": "string" }),
            Kind::Int => json!({ "type": "integer" }),
            Kind::Num => json!({ "type": "number" }),
            Kind::Bool => json!({ "type": "boolean" }),
            Kind::List => json!({ "type": "array", "items": { "type": "string" } }),
            Kind::Json => json!({}),
        };
        let mut help = self.help.to_owned();
        if let Some(default) = self.default {
            help.push_str(&format!(" Default: {default}."));
        }
        schema["description"] = json!(help);
        if !self.choices.is_empty() {
            let target = if self.kind == Kind::List {
                &mut schema["items"]
            } else {
                &mut schema
            };
            target["enum"] = json!(self.choices);
        }
        schema
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Command {
    /// Dotted for a group: `session.new` is `ma session new`.
    pub name: &'static str,
    pub summary: &'static str,
    /// What an agent needs to know beyond the summary. May be empty.
    pub details: &'static str,
    pub params: &'static [Param],
    /// Changes the design or Fusion's state.
    pub mutating: bool,
    /// Can return a picture of the viewport.
    pub image: bool,
    /// Callable from inside a script, as `ma.<name>(params)`.
    pub in_script: bool,
    /// Answered without waiting for Fusion's main thread, so it works while Fusion is busy.
    pub immediate: bool,
    pub examples: &'static [&'static str],
}

const INSPECT_SECTIONS: &[&str] = &[
    "summary",
    "components",
    "bodies",
    "sketches",
    "parameters",
    "joints",
    "cam",
    "timeline",
    "issues",
    "selection",
];
const VIEWS: &[&str] = &[
    "current", "iso", "front", "back", "left", "right", "top", "bottom",
];
const EXPORT_FORMATS: &[&str] = &[
    "f3d", "step", "iges", "sat", "smt", "stl", "3mf", "obj", "usdz",
];

pub const COMMANDS: &[Command] = &[
    Command {
        name: "status",
        summary: "Whether Fusion is reachable, what it has open and whether it is busy.",
        details: "Answers even while Fusion is busy with something else. Start here: it shows the \
                  documents, the sessions and their documents, and what is running right now.",
        params: &[],
        mutating: false,
        image: false,
        in_script: false,
        immediate: true,
        examples: &["ma status"],
    },
    Command {
        name: "run",
        summary: "Run a script against the session's design, as one undo step.",
        details: "The script is JavaScript (see `ma guide scripting`). It runs inside one Fusion \
                  command: if it throws, every change it made is rolled back, and if it finishes, \
                  the whole run is a single step in Fusion's undo history. With `probe`, the script \
                  runs to the end, its result is returned, and its changes are discarded anyway: \
                  use it to try an edit or to compute something from geometry you do not want to \
                  keep. The response has the script's `result`, its `logs`, what `changed` in the \
                  design, and `issues` if any feature ended up with a warning or an error.",
        params: &[
            param("code", Kind::Str, "The script.").required(),
            param("params", Kind::Json, "Values the script reads as `ma.params`."),
            param("probe", Kind::Bool, "Run to the end, return the result, then discard every change."),
            param("atomic", Kind::Bool, "Run as one undo step that rolls back on failure. Turn off only for work a Fusion command cannot contain.")
                .default("true"),
            param("preview", Kind::Bool, "Capture the viewport after the run, as `ma preview` does."),
            param("view", Kind::Str, "The view of that capture.").choices(VIEWS).default("iso"),
            param("inline", Kind::Bool, "With preview: also return the picture itself, base64-encoded."),
            param("timeout_ms", Kind::Int, "How long the script may run.").default("120000"),
        ],
        mutating: true,
        image: true,
        in_script: false,
        immediate: false,
        examples: &[
            "ma run box.js",
            "ma run -e 'return root.bRepBodies.count'",
            "ma run plate.js --param width=40 --param holes=4 --preview",
            "ma run risky.js --probe",
        ],
    },
    Command {
        name: "inspect",
        summary: "Describe the design: components, bodies, sketches, parameters, joints, CAM, timeline, issues.",
        details: "Lengths are in centimetres and angles in radians, as everywhere in Fusion's API. \
                  `joints` lists joints, as-built joints and rigid groups with where each stands \
                  now. `cam` lists setups, their operations with the state of each toolpath, and \
                  NC programs. `issues` lists the timeline features that carry a warning or an error.",
        params: &[
            param("what", Kind::List, "The sections wanted.").choices(INSPECT_SECTIONS).default("summary").positional(),
            param("limit", Kind::Int, "The most entries listed per section.").default("100"),
        ],
        mutating: false,
        image: false,
        in_script: true,
        immediate: false,
        examples: &[
            "ma inspect",
            "ma inspect bodies,parameters",
            "ma inspect joints",
            "ma inspect cam",
            "ma inspect timeline --limit 20",
        ],
    },
    Command {
        name: "preview",
        summary: "Capture the viewport as a PNG.",
        details: "The camera is put back afterwards unless `view` is `current`. The file is written \
                  under the project folder's `.mahito/previews` unless `out` says otherwise.",
        params: &[
            param("view", Kind::Str, "The side to look from.").choices(VIEWS).default("iso"),
            param("width", Kind::Int, "The picture's width in pixels.").default("1280"),
            param("height", Kind::Int, "The picture's height in pixels.").default("960"),
            param("fit", Kind::Bool, "Fit the whole design in the picture.").default("true"),
            param("out", Kind::Str, "Where to write the PNG, inside the project folder."),
            param("inline", Kind::Bool, "Also return the picture itself, base64-encoded."),
        ],
        mutating: false,
        image: true,
        in_script: false,
        immediate: false,
        examples: &["ma preview", "ma preview --view top --out shots/top.png"],
    },
    Command {
        name: "describe",
        summary: "Look up Fusion's API: a type's members, or one member's signature and documentation.",
        details: "Reads the API of the Fusion that is running, so it is never out of date. Give a \
                  type (`adsk.fusion.ExtrudeFeatures`, or just `ExtrudeFeatures`), a member \
                  (`ExtrudeFeatures.createInput`) or a word to search type and member names for.",
        params: &[
            param("target", Kind::Str, "A type, a member, or a search word.").required().positional(),
            param("limit", Kind::Int, "The most search matches listed.").default("40"),
        ],
        mutating: false,
        image: false,
        in_script: true,
        immediate: false,
        examples: &["ma describe Sketches", "ma describe ExtrudeFeatures.createInput", "ma describe fillet"],
    },
    Command {
        name: "export",
        summary: "Export the design, or one component of it, to a file.",
        details: "`f3d` is Fusion's own archive and keeps the timeline. The file is written inside \
                  the project folder.",
        params: &[
            param("out", Kind::Str, "The file to write, inside the project folder.").required().positional(),
            param("format", Kind::Str, "The file format. Taken from the file's extension when left out.").choices(EXPORT_FORMATS),
            param("component", Kind::Str, "The name of the component to export. The whole design when left out."),
        ],
        mutating: false,
        image: false,
        in_script: false,
        immediate: false,
        examples: &["ma export out/bracket.step", "ma export backup.f3d"],
    },
    Command {
        name: "undo",
        summary: "Undo the last steps in Fusion's undo history.",
        details: "Each `ma run` that succeeded is one step. Fusion has a single undo history per \
                  document, so this also undoes what the person at the keyboard did last.",
        params: &[param("steps", Kind::Int, "How many steps to undo.").default("1")],
        mutating: true,
        image: false,
        in_script: false,
        immediate: false,
        examples: &["ma undo", "ma undo --steps 3"],
    },
    Command {
        name: "snapshot.save",
        summary: "Keep a copy of the design as it is now, to come back to.",
        details: "The copy is a Fusion archive (f3d, timeline included) under the project folder's \
                  `.mahito/snapshots`. It is a file on this machine: nothing is saved to the cloud \
                  and the document's own saved state does not change. Take one before a long or \
                  risky stretch of work; `undo` covers the last few steps, a snapshot covers the rest.",
        params: &[
            param("name", Kind::Str, "A name to find it by later.").positional(),
            param("note", Kind::Str, "What state this is, in a sentence."),
        ],
        mutating: false,
        image: false,
        in_script: false,
        immediate: false,
        examples: &["ma snapshot save before-fillets", "ma snapshot save --note 'holes done, before shelling'"],
    },
    Command {
        name: "snapshot.list",
        summary: "List the snapshots kept for this project, newest first.",
        details: "",
        params: &[],
        mutating: false,
        image: false,
        in_script: false,
        immediate: false,
        examples: &["ma snapshot list"],
    },
    Command {
        name: "snapshot.restore",
        summary: "Open a snapshot as a new document.",
        details: "Nothing is overwritten: the snapshot opens beside the document it was taken from, \
                  unsaved, and comes to the front. A named session moves to the new document; the \
                  default session follows it because it is in front.",
        params: &[param("name", Kind::Str, "The snapshot's id or name, or `latest`.").required().positional()],
        mutating: true,
        image: false,
        in_script: false,
        immediate: false,
        examples: &["ma snapshot restore before-fillets", "ma snapshot restore latest"],
    },
    Command {
        name: "cam.enable",
        summary: "Give the document its manufacturing data, so that scripts have `cam`.",
        details: "A design has no CAM data until the Manufacture workspace is first opened on it, \
                  and until then `cam` is `null` in scripts. This opens that workspace once and \
                  goes back to the one the person was in. It does nothing when the data is there.",
        params: &[],
        mutating: true,
        image: false,
        in_script: false,
        immediate: false,
        examples: &["ma cam enable"],
    },
    Command {
        name: "cam.generate",
        summary: "Compute toolpaths and wait for them.",
        details: "Scripts create setups and operations; this computes their toolpaths, which a \
                  script cannot wait for. By default it computes only what is missing or out of \
                  date. The answer lists every operation it covered with the state of its \
                  toolpath, Fusion's warning or error for it, and the machining time.",
        params: &[
            param("setup", Kind::Str, "Only the operations of this setup."),
            param("operation", Kind::Str, "Only this operation."),
            param("all", Kind::Bool, "Compute again what is still valid, too."),
            param("timeout_ms", Kind::Int, "How long to wait for the toolpaths.").default("600000"),
        ],
        mutating: true,
        image: false,
        in_script: false,
        immediate: false,
        examples: &["ma cam generate", "ma cam generate --setup top", "ma cam generate --operation 'face top' --all"],
    },
    Command {
        name: "cam.posts",
        summary: "Search Fusion's library of post processors.",
        details: "The words are looked for in each post's name and vendor. `cam post` takes a name \
                  from this list.",
        params: &[
            param("query", Kind::Str, "Words to look for: a control or a machine maker.").positional(),
            param("limit", Kind::Int, "The most posts listed.").default("40"),
        ],
        mutating: false,
        image: false,
        in_script: false,
        immediate: false,
        examples: &["ma cam posts fanuc", "ma cam posts grbl"],
    },
    Command {
        name: "cam.post",
        summary: "Post-process a setup into NC code, in a file inside the project folder.",
        details: "Every operation of the setup needs a valid toolpath first (`cam generate`). The \
                  post processor comes from Fusion's library by name; `cam posts` searches it. The \
                  file is written, never opened in an editor, and nothing is added to the document.",
        params: &[
            param("post", Kind::Str, "The post processor's name, as `cam posts` lists it: fanuc, grbl, ...").required().positional(),
            param("setup", Kind::Str, "The setup to post. The only one when left out."),
            param("name", Kind::Str, "The program's name or number, which is also the file's name.").default("1001"),
            param("out", Kind::Str, "The folder for the file, inside the project folder.").default("nc"),
        ],
        mutating: true,
        image: false,
        in_script: false,
        immediate: false,
        examples: &["ma cam post fanuc", "ma cam post grbl --setup top --name bracket --out nc/op1"],
    },
    Command {
        name: "session.list",
        summary: "List the sessions and the document each one works on.",
        details: "",
        params: &[],
        mutating: false,
        image: false,
        in_script: false,
        immediate: false,
        examples: &["ma session list"],
    },
    Command {
        name: "session.new",
        summary: "Open a new, empty design and bind a session to it.",
        details: "A session is a name for one open document. Commands run against their session's \
                  document, whichever document is in front.",
        params: &[
            param("name", Kind::Str, "The session's name.").required().positional(),
            param("units", Kind::Str, "The design's length unit.").choices(&["mm", "cm", "m", "in", "ft"]),
        ],
        mutating: true,
        image: false,
        in_script: false,
        immediate: false,
        examples: &["ma session new bracket"],
    },
    Command {
        name: "session.attach",
        summary: "Bind a session to a document that is already open.",
        details: "",
        params: &[
            param("name", Kind::Str, "The session's name.").required().positional(),
            param("document", Kind::Str, "The document's name, or its position in `status` as `#2`. The one in front when left out."),
        ],
        mutating: false,
        image: false,
        in_script: false,
        immediate: false,
        examples: &["ma session attach bracket --document 'Bracket v3'", "ma session attach bracket --document '#2'"],
    },
    Command {
        name: "session.close",
        summary: "Forget a session. Its document stays open.",
        details: "",
        params: &[param("name", Kind::Str, "The session's name.").required().positional()],
        mutating: false,
        image: false,
        in_script: false,
        immediate: false,
        examples: &["ma session close bracket"],
    },
];

/// What each group of dotted commands is for, as the command line's help says it.
pub const GROUPS: &[(&str, &str)] = &[
    ("snapshot", "Copies of the design to come back to"),
    ("cam", "Manufacturing: toolpaths and NC code"),
    (
        "session",
        "Sessions: names for the open documents commands work on",
    ),
];

pub fn command(name: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|command| command.name == name)
}

impl Command {
    /// The command's parameters as a JSON Schema object, for MCP and for `ma describe`.
    pub fn params_schema(&self) -> Json {
        let mut properties = Map::new();
        for param in self.params {
            properties.insert(param.name.to_owned(), param.schema());
        }
        let required: Vec<&str> = self
            .params
            .iter()
            .filter(|p| p.required)
            .map(|p| p.name)
            .collect();
        json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false })
    }

    pub fn to_json(&self) -> Json {
        json!({
            "name": self.name,
            "summary": self.summary,
            "details": self.details,
            "params": self.params_schema(),
            "positional": self.params.iter().find(|param| param.positional).map(|param| param.name),
            "mutating": self.mutating,
            "image": self.image,
            "in_script": self.in_script,
            "immediate": self.immediate,
            "examples": self.examples,
        })
    }
}

/// Every command, as JSON: what the add-in loads at start.
pub fn commands_json() -> Json {
    Json::Array(COMMANDS.iter().map(Command::to_json).collect())
}

/// The error codes a response can carry, with what each means for the caller.
pub const ERROR_CODES: &[(&str, &str)] = &[
    (
        "NOT_RUNNING",
        "Fusion is not running, or the Mahito add-in is not started in it.",
    ),
    (
        "UNAUTHORIZED",
        "The request's token is not the running add-in's.",
    ),
    (
        "PROTOCOL",
        "The CLI and the add-in are different versions. Run `ma install` and restart the add-in.",
    ),
    (
        "BUSY",
        "Fusion is running another Mahito command. Retry when it is done.",
    ),
    (
        "USER_BUSY",
        "The person at the keyboard is in the middle of a Fusion command. Retry later, or pass --force.",
    ),
    (
        "UNRESPONSIVE",
        "Fusion did not pick the request up in time: a dialog is open or it is computing.",
    ),
    (
        "NO_DOCUMENT",
        "The session has no open document to work on.",
    ),
    (
        "NO_DESIGN",
        "The session's document has no design (it is a drawing, for instance).",
    ),
    (
        "BAD_PARAMS",
        "A parameter is missing, unknown or of the wrong type.",
    ),
    ("UNKNOWN_COMMAND", "There is no such command."),
    ("SYNTAX_ERROR", "The script does not parse."),
    (
        "SCRIPT_ERROR",
        "The script threw. Its changes were rolled back.",
    ),
    (
        "NO_MEMBER",
        "The script used a property or method the object does not have.",
    ),
    ("TYPE_ERROR", "Fusion refused a call's arguments."),
    ("FUSION_ERROR", "Fusion refused or failed an operation."),
    (
        "DENIED",
        "The script reached for something its capabilities do not cover.",
    ),
    ("OUTSIDE_PROJECT", "A file path leaves the project folder."),
    (
        "NO_CAM",
        "The document has no manufacturing data yet. Run `ma cam enable`.",
    ),
    (
        "NO_TOOLPATH",
        "An operation has no valid toolpath. Run `ma cam generate`, and read what it reports.",
    ),
    (
        "LIMIT",
        "The script ran past a limit (time, steps, memory, objects, output).",
    ),
    (
        "INTERNAL",
        "A bug in Mahito. The details carry a traceback.",
    ),
];

pub struct Topic {
    pub name: &'static str,
    pub summary: &'static str,
    pub text: &'static str,
}

/// The built-in guides: what `ma guide <topic>` prints and the MCP `guide` tool returns.
pub const TOPICS: &[Topic] = &[
    Topic {
        name: "start",
        summary: "What Mahito is and how to work with it.",
        text: include_str!("guide/start.md"),
    },
    Topic {
        name: "scripting",
        summary: "Writing scripts: the language, the globals, units, and Fusion's API from JavaScript.",
        text: include_str!("guide/scripting.md"),
    },
    Topic {
        name: "recipes",
        summary: "Short scripts for common modelling work.",
        text: include_str!("guide/recipes.md"),
    },
    Topic {
        name: "cam",
        summary: "Manufacturing: setups, tools, operations, toolpaths and NC code.",
        text: include_str!("guide/cam.md"),
    },
    Topic {
        name: "confinement",
        summary: "What a script may not do, and how the person running Mahito unlocks it.",
        text: include_str!("guide/confinement.md"),
    },
    Topic {
        name: "commands",
        summary: "Every command and its parameters.",
        text: "",
    },
    Topic {
        name: "errors",
        summary: "Every error code and what to do about it.",
        text: "",
    },
];

/// A guide's text. `commands` and `errors` are generated from the definitions above.
pub fn guide(topic: &str) -> Option<String> {
    let found = TOPICS.iter().find(|candidate| candidate.name == topic)?;
    Some(match topic {
        "commands" => commands_guide(),
        "errors" => {
            let mut out = String::from("# Error codes\n\n");
            for (code, meaning) in ERROR_CODES {
                out.push_str(&format!("- `{code}`: {meaning}\n"));
            }
            out
        }
        _ => found.text.to_owned(),
    })
}

/// The list `ma guide` prints when no topic is named.
pub fn guide_index() -> String {
    let mut out = String::from("Guides (ma guide <topic>):\n\n");
    for topic in TOPICS {
        out.push_str(&format!("  {:<12} {}\n", topic.name, topic.summary));
    }
    out
}

fn commands_guide() -> String {
    let mut out = String::from(
        "# Commands\n\nOn the command line: `ma <command> [--flag value]`. Over MCP: the `run` tool for scripts, `call` for the rest.\n",
    );
    for command in COMMANDS {
        out.push_str(&format!(
            "\n## {}\n\n{}\n",
            command.name.replace('.', " "),
            command.summary
        ));
        if !command.details.is_empty() {
            out.push_str(&format!(
                "\n{}\n",
                command
                    .details
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            ));
        }
        if !command.params.is_empty() {
            out.push('\n');
        }
        for param in command.params {
            let mut line = format!("- `{}`", param.name);
            if param.required {
                line.push_str(" (required)");
            }
            line.push_str(&format!(": {}", param.help));
            if !param.choices.is_empty() {
                line.push_str(&format!(" One of: {}.", param.choices.join(", ")));
            }
            if let Some(default) = param.default {
                line.push_str(&format!(" Default: {default}."));
            }
            out.push_str(&line);
            out.push('\n');
        }
        if !command.examples.is_empty() {
            out.push_str("\n```\n");
            for example in command.examples {
                out.push_str(example);
                out.push('\n');
            }
            out.push_str("```\n");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_group_of_commands_is_described() {
        for command in COMMANDS {
            if let Some((group, _)) = command.name.split_once('.') {
                assert!(
                    GROUPS.iter().any(|(name, _)| *name == group),
                    "no description for the {group} group"
                );
            }
        }
    }

    #[test]
    fn names_are_unique_and_well_formed() {
        for (index, command) in COMMANDS.iter().enumerate() {
            assert!(
                command
                    .name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c == '.'),
                "{}",
                command.name
            );
            assert!(
                COMMANDS[..index]
                    .iter()
                    .all(|other| other.name != command.name),
                "{}",
                command.name
            );
            assert!(command.summary.ends_with('.'), "{}", command.name);
            assert!(
                command.params.iter().filter(|p| p.positional).count() <= 1,
                "{}",
                command.name
            );
        }
    }

    #[test]
    fn schema_lists_required_parameters() {
        let schema = command("run").unwrap().params_schema();
        assert_eq!(schema["required"], json!(["code"]));
        assert_eq!(schema["properties"]["view"]["enum"][1], json!("iso"));
        let inspect = command("inspect").unwrap().params_schema();
        assert_eq!(
            inspect["properties"]["what"]["items"]["enum"][0],
            json!("summary")
        );
    }

    #[test]
    fn every_topic_has_text() {
        for topic in TOPICS {
            let text = guide(topic.name).unwrap();
            assert!(text.starts_with("# "), "{} has no title", topic.name);
        }
        assert!(guide("nope").is_none());
    }
}

//! `ma guide`: how to work with Mahito, for whoever has never seen it.

use crate::Failure;
use crate::commands::{COMMANDS, Place};

const PAGES: &[(&str, &str, &str)] = &[
    ("start", "What Mahito is, and how to go about things.", include_str!("guide/start.md")),
    (
        "scripting",
        "Writing scripts: the language, units, picking things, what goes wrong.",
        include_str!("guide/scripting.md"),
    ),
    ("recipes", "Scripts that work, for common modelling.", include_str!("guide/recipes.md")),
    ("fusion", "Working in Fusion, and taking designs there and back.", include_str!("guide/fusion.md")),
    ("cam", "Manufacturing in Fusion: setups, tools, toolpaths, NC code.", include_str!("guide/cam.md")),
    ("confinement", "What scripts may not do, and how to let them.", include_str!("guide/confinement.md")),
    ("commands", "Every command and its parameters.", ""),
    ("errors", "Every error code, and what to do about it.", ""),
    (
        "skill",
        "A skill file to save for your agent, so that it knows when to use ma.",
        include_str!("../../../skills/mahito/SKILL.md"),
    ),
];

const ERRORS: &[(&str, &str)] = &[
    ("NO_DOCUMENT", "There is no document to work on, or several and none was named. `ma new`, or --document."),
    ("BAD_DOCUMENT", "The document's file does not read. `ma undo` takes a change made by hand back."),
    ("BAD_PARAMS", "A parameter is missing, unknown or of the wrong kind."),
    ("UNKNOWN_COMMAND", "There is no such command here. Some only work in Fusion, some only on documents."),
    ("SYNTAX_ERROR", "The script does not parse."),
    ("SCRIPT_ERROR", "The script threw. Nothing it did was kept."),
    ("NO_MEMBER", "The object has no such property or method. The message says which one may have been meant."),
    ("READ_ONLY", "The property cannot be set."),
    ("TYPE_ERROR", "A call did not fit: the wrong kind or number of arguments."),
    (
        "BAD_EXPRESSION",
        "A dimension or parameter does not work out: an unknown name, or units that do not go together.",
    ),
    (
        "MODEL_ERROR",
        "It cannot be made with these values: a profile that is not closed, a radius too large, a name that is taken.",
    ),
    ("LOST_REFERENCE", "A feature was made on a face, edge or profile that is no longer there."),
    ("NEEDS_FUSION", "Mahito's own modeller cannot do this and says so rather than come close. Fusion may: `ma push`."),
    ("LIMIT", "The script ran out of time, memory or steps."),
    ("DENIED", "The script reached for something that has to be allowed first. See `ma guide confinement`."),
    ("OUTSIDE_PROJECT", "A file path leaves the project folder."),
    ("FILE_ERROR", "A file could not be read or written."),
    ("MISSING_FILE", "A part comes from a STEP file that is gone or has changed. Put it back, or import it again."),
    ("BUSY", "Another command is running. Try again when it is done."),
    ("NOT_RUNNING", "Fusion is not running, or the add-in is not started in it."),
    ("UNAUTHORIZED", "The token is not that of the running add-in."),
    ("PROTOCOL", "`ma` and the add-in are different versions. `ma install`, then restart Fusion."),
    ("USER_BUSY", "The person is in the middle of a command in Fusion. Try again later, or --force."),
    ("UNRESPONSIVE", "Fusion did not begin in time: a dialog is open, or it is computing."),
    ("NO_DESIGN", "The document in Fusion has no design: it is a drawing, for instance."),
    ("FUSION_ERROR", "Fusion said no. The message has its words."),
    ("NO_CAM", "The document has no manufacturing data yet. `ma fusion cam enable`."),
    ("NO_TOOLPATH", "An operation has no valid toolpath. `ma fusion cam generate`, and read what it says."),
    ("BAD_OUTLINE", "The design that came from Fusion could not be read. A mistake in Mahito, or a mix of versions."),
    (
        "WOULD_OVERWRITE",
        "A pull would replace what may only be in the document, or is not the same shape. `ma pull --overwrite` goes ahead.",
    ),
    ("INSTALL", "The add-in could not be put in place, or was not found."),
    ("INTERNAL", "A mistake in Mahito itself."),
];

pub fn topics() -> Vec<&'static str> {
    PAGES.iter().map(|(name, ..)| *name).collect()
}

pub fn index() -> String {
    let lines: String = PAGES.iter().map(|(name, about, _)| format!("\n  {name:<12} {about}")).collect();
    format!("Topics:{lines}")
}

pub fn page(topic: &str) -> Result<String, Failure> {
    match PAGES.iter().find(|(name, ..)| *name == topic) {
        Some(("commands", ..)) => Ok(commands()),
        Some(("errors", ..)) => {
            let lines: String = ERRORS.iter().map(|(code, about)| format!("- `{code}`: {about}\n")).collect();
            Ok(format!("# Error codes\n\n{lines}"))
        }
        Some((_, _, text)) => Ok((*text).to_owned()),
        None => Err(Failure::new("BAD_PARAMS", format!("There is no guide '{topic}'."))
            .hint(format!("There are: {}.", topics().join(", ")))),
    }
}

fn commands() -> String {
    let mut out = String::from(
        "# Commands\n\nOn the command line `ma <command>` works on a document and `ma fusion <command>` in Fusion, with \
         parameters as `--name value`. Over MCP, scripts go through `run` and everything else through `call`, where \
         `in` says which of the two.\n",
    );
    for command in COMMANDS {
        let typed = command.name.replace('.', " ");
        let places: Vec<String> = [(Place::Document, "ma"), (Place::Fusion, "ma fusion")]
            .iter()
            .filter(|(place, _)| command.at(*place))
            .map(|(_, before)| format!("`{before} {typed}`"))
            .collect();
        out += &format!("\n## {}\n\n{}: {}\n", command.name, places.join(", "), command.summary);
        if !command.details.is_empty() {
            out += &format!("\n{}\n", command.details.split_whitespace().collect::<Vec<_>>().join(" "));
        }
        if !command.params.is_empty() {
            out.push('\n');
        }
        for param in command.params {
            let choices = param.choices_at(param.places);
            let choices = if choices.is_empty() { String::new() } else { format!(" One of: {}.", choices.join(", ")) };
            let needed = if param.required { " (required)" } else { "" };
            let place = if param.places == [Place::Fusion] { " Only in Fusion." } else { "" };
            out += &format!("- `{}`{needed}: {}{choices}{place}\n", param.name, param.about(command.places));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every code that is given anywhere: in the crates, the scripts in them and the add-in.
    fn codes(folder: &std::path::Path, out: &mut std::collections::BTreeSet<String>) {
        for path in std::fs::read_dir(folder).into_iter().flatten().filter_map(|e| Some(e.ok()?.path())) {
            if path.is_dir() {
                codes(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs" || e == "js" || e == "py") {
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                for before in ["Failure::new(", "ModelError::new(", "fail(", "Refused("] {
                    for rest in text.split(before).skip(1) {
                        let code = rest.trim_start().strip_prefix('"').and_then(|rest| rest.split('"').next());
                        let shouted = |c: &&str| c.len() > 3 && c.chars().all(|c| c.is_ascii_uppercase() || c == '_');
                        out.extend(code.filter(shouted).map(str::to_owned));
                    }
                }
            }
        }
    }

    #[test]
    fn every_error_code_is_explained() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut given = std::collections::BTreeSet::new();
        codes(&root.join("crates"), &mut given);
        codes(&root.join("addin"), &mut given);
        assert!(given.len() > 25, "{given:?}");
        let known: Vec<&str> = ERRORS.iter().map(|(code, _)| *code).collect();
        given.retain(|code| !known.contains(&code.as_str()));
        assert!(given.is_empty(), "not in `ma guide errors`: {given:?}");
    }

    #[test]
    fn every_page_reads() {
        for topic in topics() {
            let text = page(topic).unwrap();
            // The skill is a file of its own, which starts with its front matter.
            let start = if topic == "skill" { "---\n" } else { "# " };
            assert!(text.starts_with(start) && text.len() > 500, "{topic}");
        }
        assert!(page("nope").is_err());
    }

    /// A page that names a command has to name one there is.
    #[test]
    fn pages_name_commands_that_exist() {
        let own = ["guide", "mcp", "install", "uninstall", "fusion"];
        for topic in topics() {
            let text = page(topic).unwrap();
            for part in text.split("`ma ").skip(1).chain(text.split("\nma ").skip(1)) {
                let words: Vec<&str> =
                    part.split(['`', '\n']).next().unwrap_or_default().split_whitespace().take(3).collect();
                let (place, rest) = match words.as_slice() {
                    ["fusion", rest @ ..] => (Place::Fusion, rest),
                    rest => (Place::Document, rest),
                };
                let plain = |word: &&str| word.starts_with(|c: char| c.is_ascii_lowercase());
                let Some(first) = rest.first().filter(|w| plain(w)) else { continue };
                let dotted = rest.get(1).map(|second| format!("{first}.{second}"));
                let known =
                    COMMANDS.iter().any(|c| c.at(place) && (c.name == *first || Some(c.name) == dotted.as_deref()));
                assert!(known || own.contains(first), "{topic}: `ma {}`", words.join(" "));
            }
        }
    }
}

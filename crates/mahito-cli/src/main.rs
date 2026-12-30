//! `ma`: Mahito's command line and MCP server.
//!
//! The same commands work on a document of Mahito's own, with nothing else running, and on the
//! design open in Fusion, as `ma fusion ...`. All of them come from one table, [`commands`].

mod commands;
mod compare;
mod context;
mod diff;
mod document;
mod fusion;
mod guide;
mod install;
mod kept;
mod mcp;
mod store;

use std::io::IsTerminal;
use std::path::Path;
use std::process::ExitCode;

use clap::builder::PossibleValue;
use clap::{Arg, ArgAction, ArgMatches, Command};
use mahito_script::policy::{Cap, canonical};
use serde_json::{Map, Value as Json, json};

use commands::{COMMANDS, GROUPS, Kind, Param, Place};
use context::Context;
pub use mahito_link::Failure;

/// The releases for Linux are linked with musl. With musl's own allocator, modelling and previews are
/// about 50% slower.
#[cfg(target_env = "musl")]
#[global_allocator]
static ALLOCATOR: dlmalloc::GlobalDlmalloc = dlmalloc::GlobalDlmalloc;

const ABOUT: &str = "Mahito: parametric CAD an agent can work in, with Fusion or without it.

Scripts in JavaScript against the object model of Fusion's API build a design as a document of
Mahito's own. `ma push` rebuilds it in Autodesk Fusion with its timeline, `ma pull` brings it
back, and `ma fusion ...` works in Fusion directly. `ma guide` is the place to start.";

fn cli() -> Command {
    let global = |name: &'static str, value: &'static str, help: &'static str| {
        let arg = Arg::new(name).long(name).global(true).help(help).display_order(100);
        if value.is_empty() { arg.action(ArgAction::SetTrue) } else { arg.value_name(value) }
    };
    let caps = Cap::ALL.map(Cap::name).join(", ");
    let mut root = Command::new("ma")
        .version(env!("CARGO_PKG_VERSION"))
        .about(ABOUT)
        .subcommand_required(true)
        .arg_required_else_help(true)
        .arg(
            global("document", "FILE", "The document to work on [env: MAHITO_DOCUMENT] [default: the only one here]")
                .short('d'),
        )
        .arg(global("project", "DIR", "The folder files stay in [default: the one ma is started in]"))
        .arg(
            global(
                "session",
                "NAME",
                "The session in Fusion to work in [env: MAHITO_SESSION] [default: what is in front]",
            )
            .short('s'),
        )
        .arg(
            Arg::new("allow")
                .long("allow")
                .global(true)
                .value_name("CAPABILITY")
                .action(ArgAction::Append)
                .display_order(100)
                .help(format!("Let the script do more; see `ma guide confinement`. One of: {caps}")),
        )
        .arg(global("force", "", "Go ahead although the person is in the middle of a command in Fusion"))
        .arg(global("wait-ms", "MS", "How long to wait for Fusion to begin").value_parser(clap::value_parser!(u64)))
        .arg(global("json", "", "Answer with one line of JSON: {\"ok\": ..., \"result\" or \"error\": ...}"));
    for command in COMMANDS.iter().filter(|c| c.at(Place::Document)) {
        root = root.subcommand(subcommand(command, command.name, Place::Document));
    }
    let mut there = Command::new("fusion")
        .about("The same in the design that is open in Fusion, and what only Fusion can do")
        .subcommand_required(true)
        .arg_required_else_help(true);
    for command in COMMANDS.iter().filter(|c| c.at(Place::Fusion) && !c.name.contains('.')) {
        there = there.subcommand(subcommand(command, command.name, Place::Fusion));
    }
    for (group, about) in GROUPS {
        let mut all = Command::new(*group).about(*about).subcommand_required(true).arg_required_else_help(true);
        for command in COMMANDS {
            if let Some(("", name)) = command
                .name
                .strip_prefix(group)
                .map(|rest| rest.split_at(1))
                .map(|(dot, name)| (dot.trim_start_matches('.'), name))
            {
                all = all.subcommand(subcommand(command, name, Place::Fusion));
            }
        }
        there = there.subcommand(all);
    }
    root.subcommand(there)
        .subcommand(
            Command::new("guide")
                .about("Read how to work with Mahito")
                .arg(Arg::new("topic").value_name("TOPIC").help("start, scripting, recipes, fusion, cam, ..."))
                .after_help(guide::index()),
        )
        .subcommand(
            Command::new("mcp")
                .about("Serve the same commands over MCP, on standard input and output")
                .after_help("The project folder and what --allow grants are settled here. No tool can widen them."),
        )
        .subcommand(install::install_command())
        .subcommand(install::uninstall_command())
}

fn subcommand(command: &'static commands::Command, name: &'static str, place: Place) -> Command {
    let before = if place == Place::Fusion { "ma fusion " } else { "ma " };
    let examples: String = command.examples_at(place).map(|e| format!("\n  {before}{e}")).collect();
    let details = command.details.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = Command::new(name)
        .about(command.summary.trim_end_matches('.'))
        .long_about(format!("{}\n\n{details}", command.summary).trim_end().to_owned())
        .after_help(format!("Examples:{examples}"));
    if command.name == "run" {
        out = out
            .arg(Arg::new("file").value_name("FILE").help("The script's file, or - for standard input"))
            .arg(
                Arg::new("code")
                    .short('e')
                    .long("code")
                    .value_name("SCRIPT")
                    .conflicts_with("file")
                    .help("The script itself"),
            )
            .arg(
                Arg::new("param")
                    .long("param")
                    .value_name("NAME=VALUE")
                    .action(ArgAction::Append)
                    .help("A value for ma.params; JSON if it reads as that, otherwise text"),
            );
    }
    for param in command.params_at(place).filter(|p| p.name != "code") {
        out = out.arg(argument(param, place));
    }
    out
}

fn argument(param: &'static Param, place: Place) -> Arg {
    let arg = Arg::new(param.name).help(param.about(&[place])).required(param.required);
    let arg = match param.kind {
        Kind::Flag if param.default == "true" => {
            return Arg::new(param.name)
                .long(format!("no-{}", param.flag()))
                .action(ArgAction::SetTrue)
                .help(format!("Turn this off: {}", param.help));
        }
        Kind::Flag => return arg.long(param.flag()).action(ArgAction::SetTrue),
        Kind::Whole if param.positional => arg.value_name(param.name.to_uppercase()),
        Kind::Whole => arg.value_name("N"),
        Kind::Any => arg.value_name("JSON"),
        Kind::Words => arg.value_name("WORDS").value_delimiter(',').num_args(1..),
        Kind::Text => arg.value_name(param.name.to_uppercase()),
    };
    let shown = param.choices_at(&[place]);
    // One that is not to be had here is still read, for the answer that says so.
    let all = param.choices_at(&[Place::Document]);
    let all: Vec<_> = all.into_iter().map(|c| PossibleValue::new(c).hide(!shown.contains(&c))).collect();
    let arg = if all.is_empty() { arg } else { arg.value_parser(all) };
    if param.positional { arg } else { arg.long(param.flag()) }
}

/// The parameters given on the command line, as the table wants them.
fn params(command: &commands::Command, place: Place, matches: &ArgMatches) -> Result<Map<String, Json>, Failure> {
    let wrong = |message: String| Failure::new("BAD_PARAMS", message);
    let text = |name: &str| matches.get_one::<String>(name).cloned();
    let read = |given: &str| serde_json::from_str(given).ok();
    let mut out = Map::new();
    for param in command.params_at(place).filter(|p| p.name != "code") {
        let value = match param.kind {
            Kind::Flag if !matches.get_flag(param.name) => continue,
            Kind::Flag => json!(param.default != "true"),
            Kind::Words => match matches.get_many::<String>(param.name) {
                Some(words) => json!(words.map(|word| word.trim()).collect::<Vec<_>>()),
                None => continue,
            },
            kind => match text(param.name) {
                None => continue,
                Some(given) if kind == Kind::Text => json!(given),
                Some(given) => read(&given).ok_or_else(|| {
                    let dashes = if param.positional { "" } else { "--" };
                    wrong(format!("{dashes}{} is not {given:?}.", param.flag()))
                })?,
            },
        };
        out.insert(param.name.to_owned(), value);
    }
    if command.name == "run" {
        let code = match (text("code"), text("file")) {
            (Some(code), _) => code,
            (None, Some(file)) => fusion::read_script(&file)?,
            (None, None) if !std::io::stdin().is_terminal() => fusion::read_script("-")?,
            (None, None) => return Err(wrong("run needs a script: a file, -e, or standard input.".into())),
        };
        out.insert("code".into(), json!(code));
        for given in matches.get_many::<String>("param").into_iter().flatten() {
            let (name, value) =
                given.split_once('=').ok_or_else(|| wrong(format!("--param wants NAME=VALUE, not {given:?}.")))?;
            let all = out.entry("params").or_insert_with(|| json!({}));
            if !all.is_object() {
                return Err(wrong("--param adds to an object, and --params is something else.".into()));
            }
            all[name] = read(value).unwrap_or_else(|| json!(value));
        }
    }
    Ok(out)
}

fn context(matches: &ArgMatches) -> Result<Context, Failure> {
    let named = |name: &str, variable: &str| {
        matches.get_one::<String>(name).cloned().or_else(|| std::env::var(variable).ok()).filter(|v| !v.is_empty())
    };
    let given = matches.get_one::<String>("project").map_or(".", String::as_str);
    let project = canonical(Path::new(given))
        .map_err(|e| Failure::new("BAD_PARAMS", format!("There is no project folder {given}: {e}.")))?;
    let mut allow = Vec::new();
    for name in matches.get_many::<String>("allow").into_iter().flatten().flat_map(|list| list.split(',')) {
        if Cap::parse(name.trim()).is_none() {
            let known = Cap::ALL.map(Cap::name).join(", ");
            return Err(Failure::new("BAD_PARAMS", format!("There is no capability {name:?}."))
                .hint(format!("There are: {known}.")));
        }
        allow.push(name.trim().to_owned());
    }
    // A document is named from where the command is typed, wherever the project folder is.
    let here = std::env::current_dir().unwrap_or_default();
    Ok(Context {
        project,
        document: named("document", "MAHITO_DOCUMENT").map(|d| here.join(d)),
        session: named("session", "MAHITO_SESSION"),
        allow,
        force: matches.get_flag("force"),
        wait_ms: matches.get_one::<u64>("wait-ms").copied(),
        kept: kept::folder(),
        ..Context::default()
    })
}

enum Reply {
    Text(String),
    Data(Json),
}

fn answer(matches: &ArgMatches) -> Result<Reply, Failure> {
    let (name, inner) = matches.subcommand().expect("clap asks for one");
    match name {
        "guide" => {
            let topic = inner.get_one::<String>("topic").map_or("start", String::as_str);
            return guide::page(topic).map(Reply::Text);
        }
        "install" => return install::install(inner).map(Reply::Text),
        "uninstall" => return install::uninstall(inner).map(Reply::Text),
        _ => {}
    }
    let (place, name, inner) = if name == "fusion" {
        let (first, inner) = inner.subcommand().expect("clap asks for one");
        match inner.subcommand().filter(|_| GROUPS.iter().any(|(group, _)| *group == first)) {
            Some((second, inner)) => (Place::Fusion, format!("{first}.{second}"), inner),
            None => (Place::Fusion, first.to_owned(), inner),
        }
    } else {
        (Place::Document, name.to_owned(), inner)
    };
    let mut context = context(inner)?;
    if name == "run"
        && let Some(file) = inner.get_one::<String>("file").filter(|f| *f != "-")
    {
        context.label = Path::new(file).file_name().map(|n| n.to_string_lossy().into_owned());
    }
    let params = params(commands::find(place, &name)?, place, inner)?;
    context.perform(place, &name, &params).map(Reply::Data)
}

fn main() -> ExitCode {
    let matches = match cli().try_get_matches() {
        Ok(matches) => matches,
        // Who asked for JSON gets it for a command that is not one, too. The help is not an error.
        Err(e) if e.use_stderr() && std::env::args().any(|arg| arg == "--json") => {
            let text = e.to_string();
            let (said, rest) = text.trim().split_once("\n\n").unwrap_or((text.trim(), ""));
            let failure = Failure::new("BAD_PARAMS", said.trim_start_matches("error: "));
            return report(&if rest.is_empty() { failure } else { failure.hint(rest) }, true);
        }
        Err(e) => e.exit(),
    };
    let (name, inner) = matches.subcommand().expect("clap asks for one");
    if name == "mcp" {
        return match context(inner) {
            Ok(context) => mcp::serve(&context),
            Err(failure) => report(&failure, false),
        };
    }
    let mut deepest = inner;
    while let Some((_, inner)) = deepest.subcommand() {
        deepest = inner;
    }
    let as_json = deepest.get_flag("json");
    match answer(&matches) {
        Err(failure) => report(&failure, as_json),
        Ok(reply) => {
            match reply {
                Reply::Text(text) if as_json => print(&json!({ "ok": true, "result": text }).to_string()),
                Reply::Text(text) => print(text.trim_end()),
                Reply::Data(data) if as_json => print(&json!({ "ok": true, "result": data }).to_string()),
                Reply::Data(data) => print(&format!("{data:#}")),
            }
            ExitCode::SUCCESS
        }
    }
}

/// Whoever reads this may stop halfway, as `head` does, which is no reason to panic.
fn print(text: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stdout().lock(), "{text}");
}

fn report(failure: &Failure, as_json: bool) -> ExitCode {
    if as_json {
        print(&json!({ "ok": false, "error": failure.to_json() }).to_string());
    } else {
        eprintln!("error[{}]: {}", failure.code, failure.message);
        if let Some(hint) = &failure.hint {
            eprintln!("hint: {hint}");
        }
        if !failure.details.is_null() {
            eprintln!("{:#}", failure.details);
        }
    }
    ExitCode::from(match failure.code.as_str() {
        "BAD_PARAMS" | "UNKNOWN_COMMAND" => 2,
        _ if failure.retryable => 3,
        _ => 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_line_is_well_formed() {
        cli().debug_assert();
        let parsed = cli().get_matches_from(["ma", "fusion", "cam", "post", "grbl", "--setup", "top", "--json"]);
        let inner = parsed.subcommand().unwrap().1.subcommand().unwrap().1.subcommand().unwrap().1;
        assert!(inner.get_flag("json"));
        let given = params(commands::find(Place::Fusion, "cam.post").unwrap(), Place::Fusion, inner).unwrap();
        assert_eq!(Json::Object(given), json!({ "post": "grbl", "setup": "top" }));
    }

    #[test]
    fn a_script_gets_its_values() {
        let line = "ma fusion run -e 1 --no-atomic --param width=40 --param name=lid --timeout-ms 5";
        let parsed = cli().get_matches_from(line.split(' '));
        let inner = parsed.subcommand().unwrap().1.subcommand().unwrap().1;
        let given = params(commands::find(Place::Fusion, "run").unwrap(), Place::Fusion, inner).unwrap();
        let params = json!({ "width": 40, "name": "lid" });
        assert_eq!(Json::Object(given), json!({ "atomic": false, "timeout_ms": 5, "code": "1", "params": params }));
    }
}

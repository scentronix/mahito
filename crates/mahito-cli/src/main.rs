//! `ma`: Mahito's command line and MCP server.
//!
//! Every command the add-in knows is defined once in `mahito-spec`; the subcommands here are
//! built from those definitions, so the command line, the MCP tools and the functions inside a
//! script never drift apart.

// A command produces one result and exits: an error the size of a few strings costs nothing.
#![allow(clippy::result_large_err)]

mod client;
mod install;
mod mcp;

use std::io::{IsTerminal, Read};
use std::process::ExitCode;

use clap::{Arg, ArgAction, ArgMatches, Command};
use mahito_spec::{COMMANDS, Kind};
use serde_json::{Map, Value as Json, json};

use client::{Endpoint, Failure, Request};

const ABOUT: &str = "Mahito: an agent's hands in Autodesk Fusion.

Runs scripts against the design open in Fusion, as single undo steps that roll back when they
fail, and looks at the result. `ma guide` is the place to start; `ma status` shows whether
Fusion is reachable.";

/// What every command needs to know about how `ma` was started.
#[derive(Debug, Clone, Default)]
pub struct Settings {
    pub session: Option<String>,
    pub project: Option<String>,
    pub allow: Vec<String>,
    pub force: bool,
    pub wait_ms: Option<u64>,
}

impl Settings {
    fn from_matches(matches: &ArgMatches) -> Result<Settings, Failure> {
        let env = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        let mut allow = Vec::new();
        for given in matches.get_many::<String>("allow").into_iter().flatten() {
            for name in given
                .split(',')
                .map(str::trim)
                .filter(|name| !name.is_empty())
            {
                if !mahito_spec::CAPABILITIES.contains(&name) {
                    return Err(Failure::new(
                        "BAD_PARAMS",
                        format!("There is no capability {name:?}."),
                    )
                    .hint(format!(
                        "The capabilities are: {}.",
                        mahito_spec::CAPABILITIES.join(", ")
                    )));
                }
                if !allow.iter().any(|known| known == name) {
                    allow.push(name.to_owned());
                }
            }
        }
        Ok(Settings {
            session: matches
                .get_one::<String>("session")
                .cloned()
                .or_else(|| env("MAHITO_SESSION")),
            project: matches
                .get_one::<String>("project")
                .cloned()
                .or_else(|| env("MAHITO_PROJECT")),
            allow,
            force: matches.get_flag("force"),
            wait_ms: matches.get_one::<u64>("wait-ms").copied(),
        })
    }

    /// The request for a command, with the project folder filled in: the given one, or the
    /// folder `ma` runs in when Fusion is on this machine.
    pub fn request(
        &self,
        endpoint: &Endpoint,
        cmd: &str,
        params: Json,
    ) -> Result<Request, Failure> {
        let project = match &self.project {
            Some(project) => {
                let path = std::path::Path::new(project);
                let absolute = if path.is_absolute() || !endpoint.local {
                    path.to_path_buf()
                } else {
                    std::env::current_dir()
                        .map(|here| here.join(path))
                        .unwrap_or_else(|_| path.to_path_buf())
                };
                Some(absolute.to_string_lossy().into_owned())
            }
            None if endpoint.local => std::env::current_dir()
                .ok()
                .map(|here| here.to_string_lossy().into_owned()),
            None => None,
        };
        Ok(Request {
            cmd: cmd.to_owned(),
            params,
            session: self.session.clone(),
            project,
            allow: self.allow.clone(),
            force: self.force,
            wait_ms: self.wait_ms,
        })
    }

    pub fn send(&self, cmd: &str, params: Json) -> Result<Json, Failure> {
        let endpoint = Endpoint::find()?;
        client::send(&endpoint, &self.request(&endpoint, cmd, params)?)
    }
}

fn cli() -> Command {
    let mut root = Command::new("ma")
        .version(env!("CARGO_PKG_VERSION"))
        .about(ABOUT)
        .subcommand_required(true)
        .arg_required_else_help(true)
        .arg(Arg::new("session").long("session").short('s').global(true).value_name("NAME")
            .help("The session to work in: a name for one open document [env: MAHITO_SESSION] [default: the document in front]"))
        .arg(Arg::new("project").long("project").global(true).value_name("DIR")
            .help("The folder scripts may write files in [env: MAHITO_PROJECT] [default: the current folder]"))
        .arg(Arg::new("allow").long("allow").global(true).value_name("CAPS").action(ArgAction::Append)
            .help("Capabilities to grant scripts, comma-separated (see `ma guide confinement`)"))
        .arg(Arg::new("force").long("force").global(true).action(ArgAction::SetTrue)
            .help("Run even if the person at the keyboard is in the middle of a Fusion command"))
        .arg(Arg::new("wait-ms").long("wait-ms").global(true).value_name("MS").value_parser(clap::value_parser!(u64))
            .help("How long to wait for Fusion to pick the command up"))
        .arg(Arg::new("json").long("json").global(true).action(ArgAction::SetTrue)
            .help("Print the whole response as one line of JSON"));

    root = root.subcommand(run_command());
    // `session.new` becomes `ma session new`: commands sharing a prefix share a parent.
    let mut groups: Vec<(&str, Command)> = Vec::new();
    for command in COMMANDS.iter().filter(|command| command.name != "run") {
        match command.name.split_once('.') {
            None => root = root.subcommand(spec_command(command, command.name)),
            Some((group, leaf)) => {
                let position = groups
                    .iter()
                    .position(|(name, _)| *name == group)
                    .unwrap_or_else(|| {
                        groups.push((
                            group,
                            Command::new(group)
                                .subcommand_required(true)
                                .arg_required_else_help(true)
                                .about(
                                    mahito_spec::GROUPS
                                        .iter()
                                        .find(|(name, _)| *name == group)
                                        .map_or(group, |(_, about)| *about),
                                ),
                        ));
                        groups.len() - 1
                    });
                let (name, parent) = groups.remove(position);
                groups.insert(
                    position,
                    (name, parent.subcommand(spec_command(command, leaf))),
                );
            }
        }
    }
    for (_, group) in groups {
        root = root.subcommand(group);
    }
    root.subcommand(
        Command::new("call")
            .about("Run any command by name, with its parameters as JSON")
            .arg(Arg::new("command").required(true).help("The command's name, as in `ma guide commands`"))
            .arg(Arg::new("params").help("The parameters, as a JSON object").default_value("{}")),
    )
    .subcommand(
        Command::new("guide")
            .about("Read the built-in guides (works without Fusion)")
            .arg(Arg::new("topic").help("The guide to print; leave out for the list")),
    )
    .subcommand(install::install_command())
    .subcommand(install::uninstall_command())
    .subcommand(Command::new("mcp").about(
        "Serve Mahito to an agent over MCP (stdio). --allow, --session and --project given here are fixed for the server's life",
    ))
}

fn details(command: &mahito_spec::Command) -> String {
    let mut text = command
        .details
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if !command.examples.is_empty() {
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str("Examples:\n");
        for example in command.examples {
            text.push_str(&format!("  {example}\n"));
        }
    }
    text
}

/// A subcommand built from a command's definition.
fn spec_command(command: &'static mahito_spec::Command, name: &'static str) -> Command {
    let mut out = Command::new(name)
        .about(command.summary)
        .after_help(details(command));
    for param in command.params {
        let mut help = param.help.to_owned();
        if let Some(default) = param.default {
            help.push_str(&format!(" [default: {default}]"));
        }
        if !param.choices.is_empty() {
            help.push_str(&format!(" [{}]", param.choices.join(", ")));
        }
        if param.kind == Kind::Bool {
            out = out
                .arg(
                    Arg::new(param.name)
                        .long(param.flag())
                        .action(ArgAction::SetTrue)
                        .help(help),
                )
                .arg(
                    Arg::new(format!("no-{}", param.name))
                        .long(format!("no-{}", param.flag()))
                        .action(ArgAction::SetTrue)
                        .hide(true)
                        .conflicts_with(param.name),
                );
            continue;
        }
        let mut arg = Arg::new(param.name)
            .help(help)
            .value_name(param.name.to_uppercase());
        arg = if param.positional {
            arg.required(param.required)
        } else {
            arg.long(param.flag()).required(param.required)
        };
        if param.kind == Kind::List {
            arg = arg.action(ArgAction::Append).value_delimiter(',');
        }
        out = out.arg(arg);
    }
    out
}

fn run_command() -> Command {
    let command = mahito_spec::command("run").expect("the run command is defined");
    Command::new("run")
        .about(command.summary)
        .after_help(details(command))
        .arg(Arg::new("file").help("The script's file, or - for standard input"))
        .arg(Arg::new("eval").long("eval").short('e').value_name("CODE").conflicts_with("file").help("The script itself"))
        .arg(Arg::new("param").long("param").short('p').value_name("NAME=VALUE").action(ArgAction::Append)
            .help("A value the script reads as ma.params.NAME; JSON if it parses as JSON, text otherwise"))
        .arg(Arg::new("params").long("params").value_name("JSON").help("All of ma.params, as a JSON object"))
        .arg(Arg::new("probe").long("probe").action(ArgAction::SetTrue)
            .help("Run to the end, print the result, then discard every change"))
        .arg(Arg::new("no-atomic").long("no-atomic").action(ArgAction::SetTrue).conflicts_with("probe")
            .help("Do not wrap the run in one undo step. Only for work a Fusion command cannot contain"))
        .arg(Arg::new("preview").long("preview").action(ArgAction::SetTrue).help("Capture the viewport after the run"))
        .arg(Arg::new("view").long("view").value_name("VIEW").help("The view of that capture [default: iso]"))
        .arg(Arg::new("timeout-ms").long("timeout-ms").value_name("MS").value_parser(clap::value_parser!(u64))
            .help("How long the script may run [default: 120000]"))
}

/// The parameters of a spec-built subcommand, as the JSON the add-in takes.
fn spec_params(command: &mahito_spec::Command, matches: &ArgMatches) -> Result<Json, Failure> {
    let mut params = Map::new();
    for param in command.params {
        let bad =
            |what: &str| Failure::new("BAD_PARAMS", format!("--{} takes {what}.", param.flag()));
        match param.kind {
            Kind::Bool => {
                if matches.get_flag(param.name) {
                    params.insert(param.name.to_owned(), json!(true));
                } else if matches.get_flag(&format!("no-{}", param.name)) {
                    params.insert(param.name.to_owned(), json!(false));
                }
            }
            Kind::List => {
                if let Some(values) = matches.get_many::<String>(param.name) {
                    params.insert(
                        param.name.to_owned(),
                        json!(values.cloned().collect::<Vec<_>>()),
                    );
                }
            }
            _ => {
                let Some(text) = matches.get_one::<String>(param.name) else {
                    continue;
                };
                let value = match param.kind {
                    Kind::Int => json!(text.parse::<i64>().map_err(|_| bad("a whole number"))?),
                    Kind::Num => json!(text.parse::<f64>().map_err(|_| bad("a number"))?),
                    Kind::Json => serde_json::from_str(text).map_err(|_| bad("JSON"))?,
                    _ => json!(text),
                };
                params.insert(param.name.to_owned(), value);
            }
        }
    }
    Ok(Json::Object(params))
}

fn run_params(matches: &ArgMatches) -> Result<Json, Failure> {
    let code = if let Some(code) = matches.get_one::<String>("eval") {
        code.clone()
    } else {
        match matches.get_one::<String>("file").map(String::as_str) {
            Some("-") | None => {
                if matches.get_one::<String>("file").is_none() && std::io::stdin().is_terminal() {
                    return Err(Failure::new("BAD_PARAMS", "There is no script to run.")
                        .hint("Give a file (ma run box.js), the code itself (ma run -e 'return 1'), or pipe it in."));
                }
                let mut code = String::new();
                std::io::stdin()
                    .read_to_string(&mut code)
                    .map_err(|error| {
                        Failure::new("BAD_PARAMS", format!("Could not read the script: {error}"))
                    })?;
                code
            }
            Some(path) => std::fs::read_to_string(path).map_err(|error| {
                Failure::new("BAD_PARAMS", format!("Could not read {path}: {error}"))
            })?,
        }
    };
    let mut values = match matches.get_one::<String>("params") {
        None => Map::new(),
        Some(text) => match serde_json::from_str(text) {
            Ok(Json::Object(values)) => values,
            _ => return Err(Failure::new("BAD_PARAMS", "--params takes a JSON object.")),
        },
    };
    for given in matches.get_many::<String>("param").into_iter().flatten() {
        let Some((name, value)) = given.split_once('=') else {
            return Err(Failure::new(
                "BAD_PARAMS",
                format!("--param takes NAME=VALUE, not {given:?}."),
            ));
        };
        values.insert(
            name.to_owned(),
            serde_json::from_str(value).unwrap_or_else(|_| json!(value)),
        );
    }
    let mut params = json!({ "code": code });
    if !values.is_empty() {
        params["params"] = Json::Object(values);
    }
    if matches.get_flag("probe") {
        params["probe"] = json!(true);
    }
    if matches.get_flag("no-atomic") {
        params["atomic"] = json!(false);
    }
    if matches.get_flag("preview") {
        params["preview"] = json!(true);
    }
    if let Some(view) = matches.get_one::<String>("view") {
        params["view"] = json!(view);
    }
    if let Some(timeout) = matches.get_one::<u64>("timeout-ms") {
        params["timeout_ms"] = json!(timeout);
    }
    Ok(params)
}

/// What a subcommand produced: text printed as it is, or a command's result.
enum Output {
    Text(String),
    Result(Json),
}

fn dispatch(matches: &ArgMatches, settings: &Settings) -> Result<Output, Failure> {
    let (name, sub) = matches.subcommand().expect("clap requires a subcommand");
    match name {
        "guide" => match sub.get_one::<String>("topic") {
            None => Ok(Output::Text(mahito_spec::guide_index())),
            Some(topic) => mahito_spec::guide(topic).map(Output::Text).ok_or_else(|| {
                Failure::new("BAD_PARAMS", format!("There is no guide {topic:?}."))
                    .hint(mahito_spec::guide_index())
            }),
        },
        "install" => install::install(sub).map(Output::Text),
        "uninstall" => install::uninstall(sub).map(Output::Text),
        "run" => settings.send("run", run_params(sub)?).map(Output::Result),
        "call" => {
            let command = sub.get_one::<String>("command").expect("required");
            let params: Json =
                serde_json::from_str(sub.get_one::<String>("params").expect("has a default"))
                    .map_err(|error| {
                        Failure::new(
                            "BAD_PARAMS",
                            format!("The parameters are not JSON: {error}"),
                        )
                    })?;
            settings.send(command, params).map(Output::Result)
        }
        _ => {
            // A command built from the spec, possibly inside a group (`session new`).
            let (full, leaf) = match sub.subcommand() {
                Some((leaf_name, leaf))
                    if mahito_spec::command(&format!("{name}.{leaf_name}")).is_some() =>
                {
                    (format!("{name}.{leaf_name}"), leaf)
                }
                _ => (name.to_owned(), sub),
            };
            let command = mahito_spec::command(&full).expect("built from the spec");
            settings
                .send(&full, spec_params(command, leaf)?)
                .map(Output::Result)
        }
    }
}

/// A failure, as a person reads it on standard error.
fn explain(failure: &Failure) -> String {
    let mut out = format!("ma: {}: {}\n", failure.code, failure.message);
    if let Some(details) = &failure.details
        && let Some(line) = details["line"].as_u64()
    {
        out.push_str(&format!("  at line {line}"));
        if let Some(column) = details["column"].as_u64() {
            out.push_str(&format!(", column {column}"));
        }
        out.push_str(" of the script\n");
    }
    if let Some(hint) = &failure.hint {
        out.push_str(&format!("  hint: {hint}\n"));
    }
    if let Some(details) = &failure.details {
        if details["rolled_back"].as_bool() == Some(true) {
            out.push_str("  The script's changes were rolled back.\n");
        }
        for line in details["logs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Json::as_str)
        {
            out.push_str(&format!("  log: {line}\n"));
        }
        if let Some(traceback) = details["traceback"].as_str() {
            out.push_str(traceback);
        }
    }
    out
}

fn main() -> ExitCode {
    let matches = cli().get_matches();
    let as_json = matches.get_flag("json");
    let settings = match Settings::from_matches(&matches) {
        Ok(settings) => settings,
        Err(failure) => {
            eprint!("{}", explain(&failure));
            return ExitCode::from(2);
        }
    };
    if matches.subcommand_name() == Some("mcp") {
        return mcp::serve(settings);
    }
    match dispatch(&matches, &settings) {
        Ok(Output::Text(text)) => {
            print!("{text}");
            if !text.ends_with('\n') {
                println!();
            }
            ExitCode::SUCCESS
        }
        Ok(Output::Result(result)) => {
            if as_json {
                println!("{}", json!({ "ok": true, "result": result }));
            } else {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&result).unwrap_or_default()
                );
            }
            ExitCode::SUCCESS
        }
        Err(failure) => {
            if as_json {
                println!("{}", json!({ "ok": false, "error": failure.to_json() }));
            } else {
                eprint!("{}", explain(&failure));
            }
            // 3: nothing was wrong with the request, Fusion just could not take it now.
            ExitCode::from(match failure.code.as_str() {
                "BAD_PARAMS" | "UNKNOWN_COMMAND" => 2,
                _ if failure.retryable => 3,
                _ => 1,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> ArgMatches {
        cli()
            .try_get_matches_from(std::iter::once("ma").chain(args.iter().copied()))
            .expect("the arguments parse")
    }

    #[test]
    fn the_command_line_is_well_formed() {
        cli().debug_assert();
    }

    #[test]
    fn every_spec_command_has_a_subcommand() {
        let root = cli();
        for command in COMMANDS {
            let mut at = &root;
            for part in command.name.split('.') {
                at = at
                    .find_subcommand(part)
                    .unwrap_or_else(|| panic!("no subcommand for {}", command.name));
            }
        }
    }

    #[test]
    fn flags_become_the_parameters_the_add_in_takes() {
        let matches = parse(&[
            "preview", "--view", "top", "--width", "640", "--no-fit", "--out", "a.png",
        ]);
        let (_, sub) = matches.subcommand().unwrap();
        let params = spec_params(mahito_spec::command("preview").unwrap(), sub).unwrap();
        assert_eq!(
            params,
            json!({ "view": "top", "width": 640, "fit": false, "out": "a.png" })
        );

        let matches = parse(&["inspect", "bodies,timeline", "--limit", "5"]);
        let (_, sub) = matches.subcommand().unwrap();
        let params = spec_params(mahito_spec::command("inspect").unwrap(), sub).unwrap();
        assert_eq!(
            params,
            json!({ "what": ["bodies", "timeline"], "limit": 5 })
        );
    }

    #[test]
    fn run_collects_its_code_and_parameters() {
        let matches = parse(&[
            "run",
            "-e",
            "return 1",
            "-p",
            "width=40",
            "-p",
            "name=plate",
            "-p",
            "on=true",
            "--probe",
        ]);
        let (_, sub) = matches.subcommand().unwrap();
        let params = run_params(sub).unwrap();
        assert_eq!(
            params,
            json!({ "code": "return 1", "params": { "width": 40, "name": "plate", "on": true }, "probe": true })
        );
    }

    #[test]
    fn unknown_capabilities_are_refused_before_anything_is_sent() {
        let matches = parse(&["status", "--allow", "fs,everything"]);
        let failure = Settings::from_matches(&matches).unwrap_err();
        assert_eq!(failure.code, "BAD_PARAMS");
        let matches = parse(&["status", "--allow", "fs", "--allow", "ui,fs"]);
        assert_eq!(
            Settings::from_matches(&matches).unwrap().allow,
            ["fs", "ui"]
        );
    }
}

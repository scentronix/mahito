//! `ma install` and `ma uninstall`: the add-in, where Fusion looks for add-ins.
//!
//! Its manifest and its one Python file are part of this program. The native module is built apart from it
//! (`scripts/build.sh`) and is looked for beside it, or where `scripts/install.sh` puts it.

use std::path::{Path, PathBuf};

use clap::{Arg, ArgMatches, Command};

use crate::store::{cannot, write};
use crate::{Failure, store};

/// The add-in as it was when this was built.
const FILES: &[(&str, &str)] = &[
    ("Mahito.manifest", include_str!("../../../addin/Mahito/Mahito.manifest")),
    ("Mahito.py", include_str!("../../../addin/Mahito/Mahito.py")),
];

const MODULE: &str = if cfg!(windows) { "_mahito.pyd" } else { "_mahito.abi3.so" };

pub fn install_command() -> Command {
    Command::new("install")
        .about("Put Mahito's add-in where Fusion looks for add-ins")
        .arg(
            Arg::new("dir")
                .long("dir")
                .value_name("DIR")
                .help("Fusion's folder of add-ins, if it is not in its usual place"),
        )
        .arg(
            Arg::new("module")
                .long("module")
                .value_name("FILE")
                .help("The add-in's native module, if it is not beside ma"),
        )
}

pub fn uninstall_command() -> Command {
    Command::new("uninstall").about("Remove Mahito's add-in from Fusion's folder of add-ins").arg(
        Arg::new("dir")
            .long("dir")
            .value_name("DIR")
            .help("Fusion's folder of add-ins, if it is not in its usual place"),
    )
}

fn fail(message: impl Into<String>, hint: &str) -> Failure {
    Failure::new("INSTALL", message).hint(hint)
}

/// The add-in's own folder in that of the person logged in.
fn target(matches: &ArgMatches) -> Result<PathBuf, Failure> {
    if let Some(dir) = matches.get_one::<String>("dir") {
        return Ok(Path::new(dir).join("Mahito"));
    }
    let base = if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|home| Path::new(&home).join("Library/Application Support"))
    } else if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        None
    };
    let base = base.ok_or_else(|| {
        fail(
            "Fusion runs on macOS and Windows only.",
            "Mahito works without it. To use a Fusion on another machine, install Mahito there; the README says how to \
             reach it from here.",
        )
    })?;
    let folder = base.join("Autodesk").join("Autodesk Fusion 360").join("API");
    if folder.is_dir() {
        return Ok(folder.join("AddIns").join("Mahito"));
    }
    Err(fail(
        format!("Fusion's folder is not there: {}.", folder.display()),
        "Install Fusion and start it once, or name its folder of add-ins with --dir.",
    ))
}

fn module(matches: &ArgMatches) -> Result<PathBuf, Failure> {
    if let Some(named) = matches.get_one::<String>("module") {
        return Ok(named.into());
    }
    let own = std::env::current_exe().ok().and_then(|exe| exe.canonicalize().ok());
    let beside = own.as_deref().and_then(Path::parent).map(Path::to_owned).unwrap_or_default();
    // The last is where scripts/build.sh leaves it, as seen from target/release.
    ["", "../lib/mahito", "../../addin/Mahito/lib"]
        .map(|place| beside.join(place).join(MODULE))
        .into_iter()
        .find(|path| path.is_file())
        .ok_or_else(|| {
            fail(
                format!("{MODULE} is not beside ma."),
                "Install Mahito again, or in its source run scripts/build.sh; or name the file with --module.",
            )
        })
}

/// Refuses to touch a folder that is something else.
fn check(target: &Path) -> Result<bool, Failure> {
    match target.symlink_metadata() {
        Err(_) => Ok(false),
        Ok(_) if target.join("Mahito.manifest").is_file() => Ok(true),
        Ok(_) => Err(fail(
            format!("{} is there and is not Mahito's.", target.display()),
            "Look at what it is, and move it away.",
        )),
    }
}

/// Removes a folder, or the link to one that a developer put there.
fn remove(target: &Path) -> Result<(), Failure> {
    // Elsewhere a Fusion that runs keeps what it loaded. Windows does not let go of the file, and
    // would stop halfway through the folder.
    let module = target.join("lib").join(MODULE);
    if cfg!(windows) && module.is_file() && std::fs::OpenOptions::new().write(true).open(&module).is_err() {
        return Err(fail(
            format!("{} is in use.", module.display()),
            "Quit Fusion, which has the add-in open, and try again.",
        ));
    }
    let is_link = target.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink());
    // On Windows a link to a folder is removed as a folder.
    if is_link {
        if cfg!(windows) { std::fs::remove_dir(target) } else { std::fs::remove_file(target) }
    } else {
        std::fs::remove_dir_all(target)
    }
    .map_err(cannot("removed", target))
}

pub fn install(matches: &ArgMatches) -> Result<String, Failure> {
    let target = target(matches)?;
    let module = module(matches)?;
    let native = std::fs::read(&module).map_err(cannot("read", &module))?;
    let replaces = check(&target)?;
    if replaces {
        remove(&target)?;
    }
    let lib = target.join("lib");
    std::fs::create_dir_all(&lib).map_err(store::cannot("made", &lib))?;
    for (name, text) in FILES {
        write(&target.join(name), text.as_bytes())?;
    }
    write(&lib.join(MODULE), &native)?;
    let next = if replaces {
        "It replaced the one that was there. A Fusion that is running keeps the old one until it is restarted."
    } else {
        "Fusion starts it the next time it starts. In a Fusion that is running: Utilities > Add-Ins > Scripts and \
         Add-Ins, pick Mahito, Run."
    };
    let version = env!("CARGO_PKG_VERSION");
    Ok(format!(
        "Installed Mahito's add-in {version} in {}.\n{next}\n`ma fusion status` says whether it can be reached.",
        target.display()
    ))
}

pub fn uninstall(matches: &ArgMatches) -> Result<String, Failure> {
    let target = target(matches)?;
    if !check(&target)? {
        return Ok(format!("Mahito's add-in is not in {}.", target.parent().unwrap_or(&target).display()));
    }
    remove(&target)?;
    Ok(format!("Removed {}. A Fusion that is running keeps it until it is restarted.", target.display()))
}

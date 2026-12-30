//! `ma install` and `ma uninstall`: putting the add-in where Fusion looks for add-ins.
//!
//! The add-in's Python files are part of this binary. The script engine is a native module built
//! separately (`scripts/build.sh`) and is looked for next to the binary.

use std::path::{Path, PathBuf};

use clap::{Arg, ArgAction, ArgMatches, Command};

use crate::client::Failure;

const ADDIN: &str = "Mahito";

macro_rules! addin_files {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_str!(concat!("../../../addin/Mahito/", $path)))),*]
    };
}

/// The add-in's files, as they were when this binary was built.
const FILES: &[(&str, &str)] = addin_files![
    "Mahito.py",
    "Mahito.manifest",
    "mahito_addin/__init__.py",
    "mahito_addin/cam.py",
    "mahito_addin/commands.py",
    "mahito_addin/describe.py",
    "mahito_addin/errors.py",
    "mahito_addin/host.py",
    "mahito_addin/report.py",
    "mahito_addin/server.py",
    "mahito_addin/sessions.py",
];

const ENGINE: &str = if cfg!(windows) {
    "_mahito.pyd"
} else {
    "_mahito.abi3.so"
};

/// The add-in's folder in the source tree this binary was built from, for `--link`.
const SOURCE_ADDIN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../addin/Mahito");

pub fn install_command() -> Command {
    Command::new("install")
        .about("Put the Mahito add-in where Fusion loads add-ins from")
        .after_help("Fusion starts the add-in the next time it starts. To start it in a Fusion that is already running: Utilities > Add-Ins > Scripts and Add-Ins, pick Mahito, Run.")
        .arg(Arg::new("dir").long("dir").value_name("DIR").help("Fusion's add-ins folder, if it is not in the usual place"))
        .arg(Arg::new("engine").long("engine").value_name("FILE").help("The script engine module to install [env: MAHITO_ENGINE]"))
        .arg(Arg::new("link").long("link").action(ArgAction::SetTrue)
            .help("For working on Mahito itself: link the source tree's add-in instead of copying it"))
}

pub fn uninstall_command() -> Command {
    Command::new("uninstall")
        .about("Remove the Mahito add-in from Fusion's add-ins folder")
        .arg(
            Arg::new("dir")
                .long("dir")
                .value_name("DIR")
                .help("Fusion's add-ins folder, if it is not in the usual place"),
        )
}

fn fail(message: impl Into<String>) -> Failure {
    Failure::new("INSTALL", message)
}

/// Where Fusion looks for the add-ins of the person logged in.
fn addins_dir(matches: &ArgMatches) -> Result<PathBuf, Failure> {
    if let Some(dir) = matches.get_one::<String>("dir") {
        return Ok(PathBuf::from(dir));
    }
    let relative = Path::new("Autodesk")
        .join("Autodesk Fusion 360")
        .join("API")
        .join("AddIns");
    let base = if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|home| {
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
        })
    } else if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        None
    };
    let dir = base.map(|base| base.join(relative)).ok_or_else(|| {
        fail("Fusion runs on macOS and Windows, and this is neither.")
            .hint("To install into a folder anyway, name it with --dir.")
    })?;
    if !dir.parent().is_some_and(Path::exists) {
        return Err(
            fail(format!("Fusion's folder is not there: {}.", dir.display()))
                .hint("Install Fusion and start it once, or name the add-ins folder with --dir."),
        );
    }
    Ok(dir)
}

fn find_engine(matches: &ArgMatches) -> Result<PathBuf, Failure> {
    let named = matches.get_one::<String>("engine").cloned().or_else(|| {
        std::env::var("MAHITO_ENGINE")
            .ok()
            .filter(|path| !path.is_empty())
    });
    if let Some(path) = named {
        let path = PathBuf::from(path);
        return if path.is_file() {
            Ok(path)
        } else {
            Err(fail(format!("There is no engine at {}.", path.display())))
        };
    }
    let mut candidates = Vec::new();
    if let Some(folder) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.canonicalize().ok())
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        candidates.push(folder.join(ENGINE));
        candidates.push(folder.join("..").join("lib").join("mahito").join(ENGINE));
    }
    candidates.push(Path::new(SOURCE_ADDIN).join("lib").join(ENGINE));
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .ok_or_else(|| {
            fail(format!("The script engine ({ENGINE}) is not next to ma."))
                .hint("Build it with scripts/build.sh, or name it with --engine.")
        })
}

/// Writes a file by way of a neighbour and a rename, so a Fusion that has the old one loaded
/// keeps a whole file: overwriting a native module in place can crash the process using it.
fn replace(path: &Path, contents: &[u8]) -> Result<(), Failure> {
    let scratch = path.with_extension("new");
    std::fs::write(&scratch, contents)
        .and_then(|()| std::fs::rename(&scratch, path))
        .map_err(|error| fail(format!("Could not write {}: {error}", path.display())))
}

fn remove_existing(target: &Path) -> Result<(), Failure> {
    let Ok(found) = target.symlink_metadata() else {
        return Ok(());
    };
    let removed = if found.file_type().is_symlink() {
        // A link to a folder is removed as a file on Unix and as a folder on Windows.
        std::fs::remove_file(target).or_else(|_| std::fs::remove_dir(target))
    } else if target.join("Mahito.manifest").is_file() {
        std::fs::remove_dir_all(target)
    } else {
        return Err(fail(format!(
            "{} exists and is not a Mahito add-in; it was left alone.",
            target.display()
        )));
    };
    removed.map_err(|error| fail(format!("Could not remove {}: {error}", target.display())))
}

pub fn install(matches: &ArgMatches) -> Result<String, Failure> {
    let dir = addins_dir(matches)?;
    let target = dir.join(ADDIN);
    std::fs::create_dir_all(&dir)
        .map_err(|error| fail(format!("Could not make {}: {error}", dir.display())))?;

    if matches.get_flag("link") {
        let source = Path::new(SOURCE_ADDIN).canonicalize().map_err(|_| {
            fail("--link needs the source tree this ma was built from, and it is gone.")
        })?;
        remove_existing(&target)?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(&source, &target)
            .map_err(|error| fail(format!("Could not link {}: {error}", target.display())))?;
        #[cfg(windows)]
        std::os::windows::fs::symlink_dir(&source, &target)
            .map_err(|error| fail(format!("Could not link {}: {error}", target.display())))?;
        let engine = source.join("lib").join(ENGINE);
        let note = if engine.is_file() {
            String::new()
        } else {
            format!(
                "\nThe engine is not built yet: run scripts/build.sh ({} is missing).",
                engine.display()
            )
        };
        return Ok(format!(
            "Linked {} -> {}.{note}\n{}",
            target.display(),
            source.display(),
            next_steps()
        ));
    }

    let engine = find_engine(matches)?;
    let upgrade = target.join("Mahito.manifest").is_file();
    let engine_bytes = std::fs::read(&engine)
        .map_err(|error| fail(format!("Could not read {}: {error}", engine.display())))?;
    if target
        .symlink_metadata()
        .is_ok_and(|found| found.file_type().is_symlink())
    {
        remove_existing(&target)?;
    }
    for (path, contents) in FILES {
        let file = target.join(path);
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)
                .map_err(|error| fail(format!("Could not make {}: {error}", folder.display())))?;
        }
        replace(&file, contents.as_bytes())?;
    }
    let lib = target.join("lib");
    std::fs::create_dir_all(&lib)
        .map_err(|error| fail(format!("Could not make {}: {error}", lib.display())))?;
    replace(&lib.join(ENGINE), &engine_bytes)?;
    let steps = if upgrade {
        "It replaced an installed add-in. A Fusion that is running keeps the one it loaded: restart Fusion to use this one.\nThen `ma status` shows whether it is reachable."
    } else {
        next_steps()
    };
    Ok(format!(
        "Installed the Mahito add-in {} in {}.\n{steps}",
        env!("CARGO_PKG_VERSION"),
        target.display(),
    ))
}

fn next_steps() -> &'static str {
    "Fusion starts it the next time it starts. In a Fusion that is already running: Utilities > Add-Ins > Scripts and Add-Ins, pick Mahito, Run.\nThen `ma status` shows whether it is reachable."
}

pub fn uninstall(matches: &ArgMatches) -> Result<String, Failure> {
    let target = addins_dir(matches)?.join(ADDIN);
    if target.symlink_metadata().is_err() {
        return Ok(format!(
            "The Mahito add-in is not installed ({} is not there).",
            target.display()
        ));
    }
    remove_existing(&target)?;
    Ok(format!(
        "Removed {}. A Fusion that is running keeps the add-in until it is restarted or the add-in is stopped.",
        target.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The add-in's source files, relative to its folder.
    fn sources(folder: &Path, prefix: &str, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            if entry.file_type().unwrap().is_dir() {
                if name != "lib" && name != "__pycache__" {
                    sources(&entry.path(), &format!("{prefix}{name}/"), found);
                }
            } else if name.ends_with(".py") || name.ends_with(".manifest") {
                found.push(format!("{prefix}{name}"));
            }
        }
    }

    #[test]
    fn every_file_of_the_addin_is_installed() {
        let mut found = Vec::new();
        sources(Path::new(SOURCE_ADDIN), "", &mut found);
        found.sort();
        let mut installed: Vec<String> = FILES.iter().map(|(path, _)| (*path).to_owned()).collect();
        installed.sort();
        assert_eq!(
            found, installed,
            "FILES in install.rs must list the add-in's files"
        );
    }
}

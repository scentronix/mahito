//! What a script may reach in Fusion's API.
//!
//! Scripts see Fusion's whole object model, so confinement is a deny list over it: members that
//! delete cloud data, write files, run raw text commands, change preferences, drive other add-ins
//! or block Fusion on a dialog need a capability. Capabilities are granted by the person running
//! Mahito, never by the script or the agent that wrote it.
//!
//! This is a deny list over a reflected API, not a proof. Fusion gains members every release, and
//! one that writes a file through a parameter this module does not recognise would get through.
//! `docs/confinement.md` lists the known gaps.

use std::path::{Component, Path, PathBuf};

/// Something a script cannot do unless the operator allowed it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cap {
    /// Read or write files outside the project folder.
    Fs,
    /// Save, close, open, delete, move, copy, rename or upload documents and cloud data.
    Cloud,
    /// Run Fusion's raw text commands.
    TextCommands,
    /// Change Fusion's preferences.
    Prefs,
    /// Register commands or custom events, or load and run other scripts and add-ins.
    Addins,
    /// Show dialogs or change Fusion's toolbars, palettes and workspaces.
    Ui,
    /// Make HTTP requests or open web content.
    Net,
    /// Subscribe to Fusion's events.
    Events,
    /// Change the tool, post, machine, template and material libraries.
    Libraries,
}

impl Cap {
    pub const ALL: [Cap; 9] = [
        Cap::Fs,
        Cap::Cloud,
        Cap::TextCommands,
        Cap::Prefs,
        Cap::Addins,
        Cap::Ui,
        Cap::Net,
        Cap::Events,
        Cap::Libraries,
    ];

    /// The name used on the command line and in errors.
    pub fn name(self) -> &'static str {
        match self {
            Cap::Fs => "fs",
            Cap::Cloud => "cloud",
            Cap::TextCommands => "text-commands",
            Cap::Prefs => "prefs",
            Cap::Addins => "addins",
            Cap::Ui => "ui",
            Cap::Net => "net",
            Cap::Events => "events",
            Cap::Libraries => "libraries",
        }
    }

    pub fn parse(name: &str) -> Option<Cap> {
        Cap::ALL.into_iter().find(|cap| cap.name() == name)
    }

    /// Why the capability exists, as the reason an error gives.
    pub fn reason(self) -> &'static str {
        match self {
            Cap::Fs => "it reads or writes files outside the project folder",
            Cap::Cloud => "it changes documents or cloud data outside the script's undo step",
            Cap::TextCommands => "raw text commands bypass every other check",
            Cap::Prefs => "it changes Fusion's preferences for the person using it",
            Cap::Addins => "it registers commands or events, or runs other scripts and add-ins",
            Cap::Ui => "it shows a dialog or changes Fusion's interface, which blocks or surprises the person using it",
            Cap::Net => "it reaches the network",
            Cap::Events => "scripts cannot provide the handler an event needs",
            Cap::Libraries => {
                "it changes a library of tools, posts, machines, templates or materials that other documents share"
            }
        }
    }

    /// What to do instead, when Mahito has a command for it.
    pub fn instead(self) -> Option<&'static str> {
        match self {
            Cap::Fs => Some("Use a path inside the project folder, or the export, preview and cam.post commands."),
            Cap::Cloud => Some("To keep a copy of the design, use the export command (f3d keeps the timeline)."),
            _ => None,
        }
    }
}

/// The capabilities one run has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Caps(u16);

impl Caps {
    pub fn none() -> Self {
        Caps(0)
    }

    pub fn with(mut self, cap: Cap) -> Self {
        self.0 |= 1 << cap as u16;
        self
    }

    pub fn has(self, cap: Cap) -> bool {
        self.0 & (1 << cap as u16) != 0
    }
}

/// How a member is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Get,
    Set,
    Call,
}

/// Classes no member of which is reachable without a capability: an object of one is refused
/// where it would enter the script.
const CLASS_RULES: &[(&str, Cap)] = &[
    ("HttpRequest", Cap::Net),
    ("HttpResponse", Cap::Net),
    ("Scripts", Cap::Addins),
    ("Script", Cap::Addins),
    ("CommandDefinitions", Cap::Addins),
    ("CommandDefinition", Cap::Addins),
    ("CustomEvent", Cap::Addins),
    ("Palettes", Cap::Ui),
    ("Palette", Cap::Ui),
    ("Toolbars", Cap::Ui),
    ("Toolbar", Cap::Ui),
    ("ToolbarPanels", Cap::Ui),
    ("ToolbarPanel", Cap::Ui),
    ("ToolbarPanelList", Cap::Ui),
    ("ToolbarTabs", Cap::Ui),
    ("ToolbarTab", Cap::Ui),
    ("ToolbarTabList", Cap::Ui),
    ("ToolbarControls", Cap::Ui),
    ("FileDialog", Cap::Ui),
    ("FolderDialog", Cap::Ui),
    ("ProgressDialog", Cap::Ui),
    ("ProgressBar", Cap::Ui),
    ("CloudFileDialog", Cap::Ui),
    ("CloudFolderDialog", Cap::Ui),
    ("PostEditingSession", Cap::Ui),
    ("ScriptInput", Cap::Addins),
    ("Command", Cap::Addins),
    ("CommandInputs", Cap::Addins),
    ("CustomFeatureDefinition", Cap::Addins),
    ("CAMCustomStrategyManager", Cap::Addins),
    ("CustomOperationDefinitionInput", Cap::Addins),
    ("NetworkMachineIntegrationManager", Cap::Addins),
];

/// Members that need a capability whichever way they are used.
const MEMBER_RULES: &[(&str, &str, Cap)] = &[
    ("Application", "executeTextCommand", Cap::TextCommands),
    ("Application", "registerCustomEvent", Cap::Addins),
    ("Application", "unregisterCustomEvent", Cap::Addins),
    ("Application", "fireCustomEvent", Cap::Addins),
    ("Application", "scripts", Cap::Addins),
    ("UserInterface", "messageBox", Cap::Ui),
    ("UserInterface", "inputBox", Cap::Ui),
    ("UserInterface", "selectEntity", Cap::Ui),
    ("UserInterface", "createFileDialog", Cap::Ui),
    ("UserInterface", "createFolderDialog", Cap::Ui),
    ("UserInterface", "createProgressDialog", Cap::Ui),
    ("UserInterface", "terminateActiveCommand", Cap::Ui),
    ("UserInterface", "commandDefinitions", Cap::Addins),
    ("UserInterface", "toolbars", Cap::Ui),
    ("UserInterface", "allToolbarPanels", Cap::Ui),
    ("UserInterface", "allToolbarTabs", Cap::Ui),
    ("UserInterface", "toolbarPanelsByProductType", Cap::Ui),
    ("UserInterface", "toolbarTabsByProductType", Cap::Ui),
    ("UserInterface", "palettes", Cap::Ui),
    ("Workspaces", "add", Cap::Ui),
    ("Workspace", "deleteMe", Cap::Ui),
    ("Document", "save", Cap::Cloud),
    ("Document", "saveAs", Cap::Cloud),
    ("Document", "close", Cap::Cloud),
    ("Documents", "add", Cap::Cloud),
    ("Documents", "open", Cap::Cloud),
    ("Documents", "openUsingContext", Cap::Cloud),
    ("Component", "saveCopyAs", Cap::Cloud),
    ("FlatPatternComponent", "saveCopyAs", Cap::Cloud),
    ("Document", "saveDataVersion", Cap::Cloud),
    ("Document", "saveMilestone", Cap::Cloud),
    ("ImportManager", "importToNewDocument", Cap::Cloud),
    ("AnimationManager", "publishVideo", Cap::Cloud),
    ("UserInterface", "createCloudFileDialog", Cap::Ui),
    ("UserInterface", "createCloudFolderDialog", Cap::Ui),
    ("HoleManagerRecognizedHoleGroup", "openCurrentHoleTemplateForEditing", Cap::Ui),
    // Unsupported and undocumented: nothing a script needs, and `token` may be a credential.
    ("Application", "token", Cap::Net),
    ("Application", "crashDescription", Cap::Addins),
    ("SceneSettings", "saveAsDefaults", Cap::Prefs),
    ("PMISettings", "saveAsUserDefault", Cap::Prefs),
    ("CAMParameter", "saveExpressionAsUserDefault", Cap::Prefs),
    ("HoleToolpathOptions", "saveCurrentToolLibrarySelectionAsDefault", Cap::Prefs),
    // Posting writes where the NC program says, sends to Fusion Team, and can open an editor or
    // a browser. The `cam.post` command does it into the project folder.
    ("CAM", "postProcess", Cap::Fs),
    ("CAM", "postProcessAll", Cap::Fs),
    ("NCProgram", "postProcess", Cap::Fs),
    ("CAM", "generateSetupSheet", Cap::Fs),
    ("CAM", "generateAllSetupSheets", Cap::Fs),
    ("CAMLibrary", "createFolder", Cap::Libraries),
    ("CAMLibrary", "deleteFolder", Cap::Libraries),
    ("CAMLibrary", "deleteAsset", Cap::Libraries),
    ("ToolLibraries", "importToolLibrary", Cap::Libraries),
    ("ToolLibraries", "updateToolLibrary", Cap::Libraries),
    ("MachineLibrary", "importMachine", Cap::Libraries),
    ("PostLibrary", "importPostConfiguration", Cap::Libraries),
    ("PrintSettingLibrary", "importPrintSetting", Cap::Libraries),
    ("StockMaterialLibrary", "importStockMaterial", Cap::Libraries),
    ("CAMTemplateLibrary", "importTemplate", Cap::Libraries),
    ("CAMTemplate", "save", Cap::Libraries),
    ("Machine", "save", Cap::Libraries),
    ("HoleManagerRecognizedHoleGroup", "saveChangesToCurrentHoleTemplate", Cap::Libraries),
    ("MaterialLibraries", "load", Cap::Libraries),
    ("MaterialLibrary", "unload", Cap::Libraries),
    ("FavoriteMaterials", "add", Cap::Libraries),
    ("FavoriteAppearances", "add", Cap::Libraries),
];

/// Properties that are free to read and need a capability to change.
const SET_RULES: &[(&str, &str, Cap)] = &[
    ("ApplicationFolders", "defaultPathForScriptsAndAddIns", Cap::Prefs),
    ("STLExportOptions", "printUtility", Cap::Ui),
    ("C3MFExportOptions", "printUtility", Cap::Ui),
    ("OBJExportOptions", "printUtility", Cap::Ui),
];

/// Properties that hand the export to another program when switched on. Switching them off,
/// as every export sample does, is free.
const LAUNCH_SWITCHES: &[&str] = &["sendToPrintUtility"];

/// What setting `member` to a true value needs beyond `member_rule`, if anything.
pub fn switch_rule(member: &str, on: bool) -> Option<Cap> {
    (on && LAUNCH_SWITCHES.contains(&member)).then_some(Cap::Ui)
}

/// What a script may call on the cloud data classes (`DataFile`, `DataFolder`, `Data`, ...)
/// without `cloud`: looking things up. Every other call there is taken to change cloud data, so
/// a verb Autodesk adds later is closed until someone decides otherwise.
const CLOUD_READS: &[&str] =
    &["item", "itemById", "itemByName", "asArray", "findFileById", "findFolderById", "refresh", "assemblyPIMData"];

/// What a class as a whole needs, if anything.
pub fn class_rule(class: &str) -> Option<Cap> {
    CLASS_RULES.iter().find(|(name, _)| *name == class).map(|(_, cap)| *cap)
}

/// Whether a class is one of the cloud data classes, whose changing members need `cloud`.
fn is_cloud_class(class: &str) -> bool {
    class.starts_with("Data") && class != "DataObject" || class == "DesignDataFile" || class == "SharedLink"
}

/// What using `member` of `class` in this way needs, if anything.
pub fn member_rule(class: &str, member: &str, how: Use) -> Option<Cap> {
    if let Some((_, _, cap)) = MEMBER_RULES.iter().find(|(c, m, _)| *c == class && *m == member) {
        return Some(*cap);
    }
    if how == Use::Set
        && let Some((_, _, cap)) = SET_RULES.iter().find(|(c, m, _)| *c == class && *m == member)
    {
        return Some(*cap);
    }
    if is_cloud_class(class) && (how == Use::Set || how == Use::Call && !CLOUD_READS.contains(&member)) {
        return Some(Cap::Cloud);
    }
    if how == Use::Set && class.ends_with("Preferences") {
        return Some(Cap::Prefs);
    }
    None
}

/// `class_rule` for a class and everything it inherits from: the nearest rule wins.
pub fn class_rule_in(lineage: &[String]) -> Option<Cap> {
    lineage.iter().find_map(|class| class_rule(class))
}

/// `member_rule` for a class and everything it inherits from. Scripts never hold a plain
/// `Document`: they hold a `FusionDocument`, which inherits `close` and `save` from it.
pub fn member_rule_in(lineage: &[String], member: &str, how: Use) -> Option<Cap> {
    lineage.iter().find_map(|class| member_rule(class, member, how))
}

/// Calls that cannot work from inside a script whatever it is allowed, with why and the command
/// that does the job. No capability lifts these: nothing is being protected, the call is broken.
const COMMAND_ONLY: &[(&str, &str, &str, &str)] = &[
    (
        "CAM",
        "generateToolpath",
        "toolpaths compute after the script's command has ended, and starting them from inside it discards the ones there are",
        "cam.generate",
    ),
    (
        "CAM",
        "generateAllToolpaths",
        "toolpaths compute after the script's command has ended, and starting them from inside it discards the ones there are",
        "cam.generate",
    ),
];

/// Why a call cannot work in a script and the command to use instead, if it is such a call.
pub fn command_only_in(lineage: &[String], member: &str) -> Option<(&'static str, &'static str)> {
    COMMAND_ONLY
        .iter()
        .find(|(class, name, _, _)| *name == member && lineage.iter().any(|own| own == class))
        .map(|(_, _, why, command)| (*why, *command))
}

/// Whether a parameter or property of that name holds a file path.
///
/// Only text is ever treated as a path, so a name that also fits an object (`path` is a sketch
/// path in `SweepFeatureInput`, `folder` a cloud folder in `DataFile.copy`) costs nothing. The
/// names that would be wrong for text are ruled out: `folderName` names a folder inside a
/// library, and `stepFileContents` is a file's text.
pub fn is_path_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.contains("contents") || lower.contains("base64") || lower.ends_with("profile") {
        return false;
    }
    if lower.contains("filename") {
        return true;
    }
    if lower.ends_with("name") || lower.ends_with("names") {
        return false;
    }
    lower.ends_with("path")
        || lower.ends_with("paths")
        || lower.contains("pathfor")
        || lower.ends_with("folder")
        || lower.ends_with("directory")
        || lower.ends_with("file")
        || lower == "htmlfileurl"
}

/// Whether text reads as a file path that is not relative to the project folder: absolute, in
/// the home folder, a `file:` URL, or climbing out with `..`.
///
/// Fusion takes file paths in places no name gives away (a CAM parameter's value, an argument of
/// a method whose parameters are not declared), so text like this is checked wherever it goes.
pub fn looks_like_path(text: &str) -> bool {
    // `a/../../b` climbs out as well.
    if text.split(['/', '\\']).any(|part| part == "..") {
        return true;
    }
    let bytes = text.as_bytes();
    match bytes {
        [b'/', next, ..] => !next.is_ascii_whitespace(),
        [b'~'] | [b'~', b'/' | b'\\', ..] => true,
        [b'\\', next, ..] => !next.is_ascii_whitespace(),
        [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic() => true,
        // On Windows `C:a` is a file too, in the folder that drive was last in. `A:1` is what
        // Fusion calls the first occurrence of a component A, and `A:1+B:2` one inside it.
        [drive, b':', next, ..] if cfg!(windows) && drive.is_ascii_alphabetic() => {
            let numbered = |name: &str| {
                name.rsplit_once(':').is_some_and(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            };
            !next.is_ascii_whitespace() && !text.split('+').all(numbered)
        }
        _ => bytes.len() >= 5 && bytes[..5].eq_ignore_ascii_case(b"file:"),
    }
}

/// The path a `file:` URL names, if this is one of this machine: `file:///a%20b`, `file:/a%20b`.
fn file_url(text: &str) -> Option<String> {
    let rest = text.get(..5).filter(|scheme| scheme.eq_ignore_ascii_case("file:")).map(|_| &text[5..])?;
    let path = match rest.strip_prefix("//") {
        Some(rest) => rest.strip_prefix("localhost").filter(|path| path.starts_with('/')).unwrap_or(rest),
        None => rest,
    };
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let code = (bytes[i] == b'%').then(|| path.get(i + 1..i + 3)).flatten();
        if let Some(byte) = code.and_then(|digits| u8::from_str_radix(digits, 16).ok()) {
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let path = String::from_utf8(out).ok()?;
    // In `file:///C:/a` the drive comes after a slash that is the URL's, not the path's.
    let drive = matches!(path.as_bytes(), [b'/', drive, b':', ..] if drive.is_ascii_alphabetic());
    Some(if cfg!(windows) && drive { path[1..].to_owned() } else { path })
}

/// Why a path was refused.
#[derive(Debug, PartialEq, Eq)]
pub enum PathError {
    /// The run has no project folder, so no path is inside it.
    NoProject,
    /// The path leaves the project folder.
    Outside { resolved: PathBuf, project: PathBuf },
}

/// Resolves a path a script gave: relative paths are taken from the project folder, and without
/// `fs` the result must stay inside that folder once symlinks are followed.
pub fn resolve_path(given: &str, project: Option<&Path>, caps: Caps) -> Result<PathBuf, PathError> {
    let told = file_url(given);
    let given = told.as_deref().unwrap_or(given);
    // `~/x` means the home folder to whoever wrote it, not a folder named `~` in the project.
    let home = given
        .strip_prefix("~/")
        .or_else(|| given.strip_prefix("~\\"))
        .or_else(|| (given == "~").then_some(""))
        .and_then(|rest| {
            let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
            Some(Path::new(&home).join(rest))
        });
    let given = home.as_deref().unwrap_or(Path::new(given));
    let joined = match (given.is_absolute(), project) {
        (true, _) => given.to_path_buf(),
        (false, Some(project)) => project.join(given),
        (false, None) => return Err(PathError::NoProject),
    };
    let joined = normalize(&joined);
    if caps.has(Cap::Fs) {
        return Ok(plain(real_path(&joined)));
    }
    inside(&joined, project.ok_or(PathError::NoProject)?)
}

/// The path with symlinks followed, if that is in the project folder. `path` is absolute.
pub fn inside(path: &Path, project: &Path) -> Result<PathBuf, PathError> {
    let joined = normalize(path);
    // Asked of the system, for which `link/..` is not where the link is.
    let project = project.canonicalize().unwrap_or_else(|_| real_path(&normalize(project)));
    #[cfg(windows)]
    if is_elsewhere(&joined, &project) {
        return Err(PathError::Outside { resolved: joined, project: plain(project) });
    }
    if let Some(resolved) = dead_link(&joined) {
        return Err(PathError::Outside { resolved, project: plain(project) });
    }
    let resolved = real_path(&joined);
    if resolved.starts_with(&project) {
        Ok(plain(resolved))
    } else {
        Err(PathError::Outside { resolved: plain(resolved), project: plain(project) })
    }
}

/// Removes `.` and `..` without touching the filesystem.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(part);
                }
            }
            other => out.push(other),
        }
    }
    out
}

/// The path with symlinks followed, written the way people and other programs write it.
pub fn canonical(path: &Path) -> std::io::Result<PathBuf> {
    path.canonicalize().map(plain)
}

/// Windows answers with `\\?\C:\a`, which not every program takes for `C:\a`. This is the second,
/// where it means the same: in the first form names are literal, in the second Windows drops a dot
/// or a space at the end and takes some names for devices. Compare paths before this, not after.
fn plain(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    if let Some(Component::Prefix(prefix)) = path.components().next() {
        use std::os::windows::ffi::OsStrExt;
        use std::path::Prefix::{VerbatimDisk, VerbatimUNC};
        let start = match prefix.kind() {
            VerbatimDisk(drive) => format!(r"{}:\", char::from(drive)),
            VerbatimUNC(server, share) => format!(r"\\{}\{}\", server.to_string_lossy(), share.to_string_lossy()),
            _ => return path,
        };
        let mut out = PathBuf::from(start);
        for part in path.components().skip(2) {
            match part {
                Component::Normal(name) if name.to_str().is_some_and(is_plain_name) => out.push(name),
                _ => return path,
            }
        }
        // Written plainly, a path this long is one that Windows may not open.
        return if out.as_os_str().encode_wide().count() < 240 { out } else { path };
    }
    path
}

/// Whether Windows takes a name in a path for just that name.
#[cfg(any(windows, test))]
fn is_plain_name(name: &str) -> bool {
    if name.is_empty() || name.ends_with(['.', ' ']) || name.contains(['/', '\\', ':']) {
        return false;
    }
    let stem = name.split('.').next().unwrap_or(name).trim_end().to_uppercase();
    let numbered = ["COM", "LPT"].iter().filter_map(|device| stem.strip_prefix(device));
    !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        && !numbered.into_iter().any(|rest| {
            let mut rest = rest.chars();
            matches!((rest.next(), rest.next()), (Some('0'..='9' | '¹' | '²' | '³'), None))
        })
}

/// Whether a path is on another machine or a device, and not on the share the project is on.
/// Only asking Windows about such a path makes it connect there.
#[cfg(windows)]
fn is_elsewhere(path: &Path, project: &Path) -> bool {
    use std::path::Prefix::{Disk, UNC, VerbatimDisk, VerbatimUNC};
    let share = |path: &Path| match path.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Disk(_) | VerbatimDisk(_) => None,
            UNC(server, share) | VerbatimUNC(server, share) => {
                Some((server.to_ascii_lowercase(), share.to_ascii_lowercase()))
            }
            _ => Some(Default::default()),
        },
        _ => None,
    };
    share(path).is_some_and(|there| share(project) != Some(there))
}

/// Where a link on the way leads that has nothing at its end. Writing to it makes a file there,
/// and there is no telling where that is, so no such path counts as inside.
fn dead_link(path: &Path) -> Option<PathBuf> {
    let last = path.ancestors().find(|part| part.symlink_metadata().is_ok())?;
    if last.canonicalize().is_ok() { None } else { Some(last.read_link().unwrap_or_else(|_| last.to_owned())) }
}

/// The path with symlinks followed in its longest existing prefix. The rest, which does not exist
/// yet, is kept as written: a file about to be created has no links of its own to follow.
fn real_path(path: &Path) -> PathBuf {
    let mut existing = path.to_path_buf();
    let mut rest = Vec::new();
    loop {
        if let Ok(real) = existing.canonicalize() {
            let mut out = real;
            for part in rest.iter().rev() {
                out.push(part);
            }
            return out;
        }
        match (existing.file_name(), existing.parent()) {
            (Some(name), Some(parent)) => {
                rest.push(name.to_os_string());
                existing = parent.to_path_buf();
            }
            _ => return path.to_path_buf(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn needs(classes: &[&str], member: &str, how: Use) -> Option<&'static str> {
        let lineage: Vec<String> = classes.iter().map(|c| (*c).to_owned()).collect();
        class_rule_in(&lineage).or_else(|| member_rule_in(&lineage, member, how)).map(Cap::name)
    }

    #[test]
    fn capabilities_are_known_by_name() {
        for cap in Cap::ALL {
            assert_eq!(Cap::parse(cap.name()), Some(cap));
        }
        assert_eq!(Cap::parse("everything"), None);
    }

    #[test]
    fn what_reaches_past_the_design_needs_a_capability() {
        use Use::{Call, Get, Set};
        for (classes, member, how, cap) in [
            (&["Application"][..], "executeTextCommand", Call, Some("text-commands")),
            (&["Application"], "activeProduct", Get, None),
            // A rule holds for what inherits from its class: scripts hold a FusionDocument.
            (&["FusionDocument", "Document", "Base"], "close", Call, Some("cloud")),
            (&["FusionDocument", "Document", "Base"], "name", Get, None),
            (&["CloudFileDialog", "FileDialog", "Base"], "title", Get, Some("ui")),
            // Cloud data: looking is free, and any verb not known to be a look is not.
            (&["DataFile"], "name", Get, None),
            (&["DataFile"], "name", Set, Some("cloud")),
            (&["DataFile"], "deleteMe", Call, Some("cloud")),
            (&["DataFile"], "someNewVerb", Call, Some("cloud")),
            (&["DataFolders"], "itemByName", Call, None),
            (&["SharedLink"], "isShared", Get, None),
            (&["SharedLink"], "isShared", Set, Some("cloud")),
            (&["DataObject"], "add", Call, None), // the clipboard's, not the cloud's
            (&["GeneralPreferences"], "userLanguage", Get, None),
            (&["GeneralPreferences"], "userLanguage", Set, Some("prefs")),
            (&["SceneSettings"], "saveAsDefaults", Call, Some("prefs")),
            (&["ToolLibraries", "CAMLibrary"], "toolLibraryAtURL", Call, None),
            (&["ToolLibraries", "CAMLibrary"], "deleteAsset", Call, Some("libraries")),
            (&["NCProgram"], "postProcess", Call, Some("fs")),
            (&["CAM"], "generateSetupSheet", Call, Some("fs")),
            (&["NCPrograms"], "add", Call, None),
            (&["STLExportOptions"], "printUtility", Get, None),
            (&["STLExportOptions"], "printUtility", Set, Some("ui")),
        ] {
            assert_eq!(needs(classes, member, how), cap, "{classes:?}.{member} {how:?}");
        }
        assert_eq!(switch_rule("sendToPrintUtility", true), Some(Cap::Ui));
        assert_eq!(switch_rule("sendToPrintUtility", false), None);
        let cam = ["CAM".to_owned(), "Product".to_owned()];
        assert_eq!(command_only_in(&cam, "generateAllToolpaths").map(|(_, command)| command), Some("cam.generate"));
        assert_eq!(command_only_in(&cam, "clearAllToolpaths"), None);
    }

    #[test]
    fn names_that_hold_a_path_are_told_from_those_that_do_not() {
        for name in [
            "fullFilename",
            "destFileName",
            "filePath",
            "exportDXFDirectory",
            "localFolder",
            "helpFile",
            "htmlFileURL",
            "defaultPathForScriptsAndAddIns",
            "imageFile",
            "filenames",
        ] {
            assert!(is_path_name(name), "{name}");
        }
        for name in
            ["profile", "profiles", "folderName", "pathEntity", "stepFileContents", "fileContentsBase64", "url", "name"]
        {
            assert!(!is_path_name(name), "{name}");
        }
    }

    #[test]
    fn text_that_reads_as_a_path_is_noticed() {
        for text in [
            "/etc/hosts",
            "~/x.step",
            "~",
            "C:\\Users\\x",
            "c:/x",
            "\\\\server\\share",
            "\\Users\\x",
            "../x",
            "..",
            "a/../x",
            "FILE:/x",
        ] {
            assert!(looks_like_path(text), "{text:?}");
        }
        for text in [
            "out/part.step",
            "6 mm",
            "width / 2",
            "/ 2",
            "/",
            "",
            "a: b",
            "A:1",
            "A:1+B:12",
            "https://example.com",
            "..x",
            "~x",
        ] {
            assert!(!looks_like_path(text), "{text:?}");
        }
        for text in ["C:x.step", "C:1.step", "C:x+y:1"] {
            assert_eq!(looks_like_path(text), cfg!(windows), "{text:?}");
        }
    }

    #[test]
    fn names_that_windows_reads_as_something_else_are_known() {
        for name in ["part.step", "a b.step", "COM", "COM10.step", "console", ".mahito", "é.step", "LPTX"] {
            assert!(is_plain_name(name), "{name}");
        }
        for name in ["a.", "a ", "..", "nul", "NUL.step", "com3.step", "LPT¹", "aux .txt", "a:b", "a/b", ""] {
            assert!(!is_plain_name(name), "{name}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_has_no_other_way_out() {
        let base = canonical(&std::env::temp_dir()).unwrap().join(format!("mahito-windows-{}", std::process::id()));
        let (project, other) = (base.join("project"), base.join("other"));
        for folder in [&project, &other] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([project.join("link"), other.clone()])
            .output();
        assert!(made.unwrap().status.success());
        let at = |given: &str| resolve_path(given, Some(&project), Caps::none());
        let outside = |given: &str| matches!(at(given), Err(PathError::Outside { .. }));
        assert!(!at("a.step").unwrap().to_string_lossy().starts_with(r"\\?\"));
        assert!(outside(r"link\a.step") && outside(r"link.\a.step"));
        // Written so, the dot is part of the name, and it has to stay written so.
        let literal = format!(r"\\?\{}\link.\a.step", project.display());
        assert!(outside(&literal) || at(&literal).unwrap().to_string_lossy().starts_with(r"\\?\"));
        for given in [r"\\nowhere.invalid\share\a", r"\\?\UNC\nowhere.invalid\share\a", r"\\.\pipe\a", r"\a", r"C:\a"] {
            assert!(outside(given), "{given}");
        }
        // A path too long to be written plainly is still inside.
        let long = format!("{}/a.step", vec!["a".repeat(60); 5].join("/"));
        for _ in 0..2 {
            let path = at(&long).unwrap();
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        std::fs::remove_dir(project.join("link")).unwrap();
        std::fs::remove_dir_all(base.canonicalize().unwrap()).unwrap();
    }

    #[test]
    fn paths_stay_in_the_project_folder() {
        let base = std::env::temp_dir().join(format!("mahito-policy-{}", std::process::id()));
        let (project, other) = (base.join("project"), base.join("other"));
        for folder in [&project, &other] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let at = |given: &str, caps| resolve_path(given, Some(&project), caps);
        let real = canonical(&project).unwrap();
        assert_eq!(at("out/part.step", Caps::none()), Ok(real.join("out/part.step")));
        assert_eq!(at(&project.join("a.step").to_string_lossy(), Caps::none()), Ok(real.join("a.step")));
        let file = project.join("a b.step").to_string_lossy().replace('\\', "/").replace(' ', "%20");
        let url = |of: &str| format!("file://{of}/{}", file.trim_start_matches('/'));
        for of in ["", "localhost"] {
            assert_eq!(at(&url(of), Caps::none()), Ok(real.join("a b.step")), "{of}");
        }
        for outside in [
            "../other/a.step",
            "out/../../a.step",
            "/etc/hosts",
            "file:///etc/hosts",
            "file:/etc/hosts",
            "file://localhost/etc/hosts",
            "file:///%65tc/hosts",
            "~/a.step",
        ] {
            assert!(matches!(at(outside, Caps::none()), Err(PathError::Outside { .. })), "{outside}");
            assert!(at(outside, Caps::none().with(Cap::Fs)).is_ok(), "{outside}");
        }
        assert_eq!(resolve_path("a.step", None, Caps::none()), Err(PathError::NoProject));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&other, project.join("way-out")).unwrap();
            assert!(matches!(at("way-out/a.step", Caps::none()), Err(PathError::Outside { .. })));
            // Nothing is there yet, and writing would make it.
            std::os::unix::fs::symlink(other.join("new.step"), project.join("dead.step")).unwrap();
            std::os::unix::fs::symlink(other.join("new"), project.join("dead")).unwrap();
            for dead in ["dead.step", "dead/a.step"] {
                assert!(matches!(at(dead, Caps::none()), Err(PathError::Outside { .. })), "{dead}");
            }
            // `way-in/..` is the project, and not the folder that `way-in` is in.
            std::fs::create_dir(project.join("part")).unwrap();
            std::os::unix::fs::symlink(project.join("part"), other.join("way-in")).unwrap();
            let back = other.join("way-in/..");
            assert!(matches!(resolve_path("a.step", Some(&back), Caps::none()), Err(PathError::Outside { .. })));
        }
        std::fs::remove_dir_all(base).unwrap();
    }
}

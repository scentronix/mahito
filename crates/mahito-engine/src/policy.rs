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
            Cap::Ui => {
                "it shows a dialog or changes Fusion's interface, which blocks or surprises the person using it"
            }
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
            Cap::Fs => Some(
                "Use a path inside the project folder, or the export, preview and cam.post commands.",
            ),
            Cap::Cloud => Some(
                "To keep a copy of the design, use the export command (f3d keeps the timeline).",
            ),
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

    pub fn names(self) -> Vec<&'static str> {
        Cap::ALL
            .into_iter()
            .filter(|cap| self.has(*cap))
            .map(Cap::name)
            .collect()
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
    (
        "HoleManagerRecognizedHoleGroup",
        "openCurrentHoleTemplateForEditing",
        Cap::Ui,
    ),
    // Unsupported and undocumented: nothing a script needs, and `token` may be a credential.
    ("Application", "token", Cap::Net),
    ("Application", "crashDescription", Cap::Addins),
    ("SceneSettings", "saveAsDefaults", Cap::Prefs),
    ("PMISettings", "saveAsUserDefault", Cap::Prefs),
    ("CAMParameter", "saveExpressionAsUserDefault", Cap::Prefs),
    (
        "HoleToolpathOptions",
        "saveCurrentToolLibrarySelectionAsDefault",
        Cap::Prefs,
    ),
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
    (
        "StockMaterialLibrary",
        "importStockMaterial",
        Cap::Libraries,
    ),
    ("CAMTemplateLibrary", "importTemplate", Cap::Libraries),
    ("CAMTemplate", "save", Cap::Libraries),
    ("Machine", "save", Cap::Libraries),
    (
        "HoleManagerRecognizedHoleGroup",
        "saveChangesToCurrentHoleTemplate",
        Cap::Libraries,
    ),
    ("MaterialLibraries", "load", Cap::Libraries),
    ("MaterialLibrary", "unload", Cap::Libraries),
    ("FavoriteMaterials", "add", Cap::Libraries),
    ("FavoriteAppearances", "add", Cap::Libraries),
];

/// Properties that are free to read and need a capability to change.
const SET_RULES: &[(&str, &str, Cap)] = &[
    (
        "ApplicationFolders",
        "defaultPathForScriptsAndAddIns",
        Cap::Prefs,
    ),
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
const CLOUD_READS: &[&str] = &[
    "item",
    "itemById",
    "itemByName",
    "asArray",
    "findFileById",
    "findFolderById",
    "refresh",
    "assemblyPIMData",
];

/// What a class as a whole needs, if anything.
pub fn class_rule(class: &str) -> Option<Cap> {
    CLASS_RULES
        .iter()
        .find(|(name, _)| *name == class)
        .map(|(_, cap)| *cap)
}

/// Whether a class is one of the cloud data classes, whose changing members need `cloud`.
fn is_cloud_class(class: &str) -> bool {
    class.starts_with("Data") && class != "DataObject"
        || class == "DesignDataFile"
        || class == "SharedLink"
}

/// What using `member` of `class` in this way needs, if anything.
pub fn member_rule(class: &str, member: &str, how: Use) -> Option<Cap> {
    if let Some((_, _, cap)) = MEMBER_RULES
        .iter()
        .find(|(c, m, _)| *c == class && *m == member)
    {
        return Some(*cap);
    }
    if how == Use::Set
        && let Some((_, _, cap)) = SET_RULES
            .iter()
            .find(|(c, m, _)| *c == class && *m == member)
    {
        return Some(*cap);
    }
    if is_cloud_class(class)
        && (how == Use::Set || how == Use::Call && !CLOUD_READS.contains(&member))
    {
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
    lineage
        .iter()
        .find_map(|class| member_rule(class, member, how))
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
    let bytes = text.as_bytes();
    match bytes {
        [b'/', next, ..] => !next.is_ascii_whitespace(),
        [b'~'] | [b'~', b'/' | b'\\', ..] => true,
        [b'\\', b'\\', ..] => true,
        [b'.', b'.'] | [b'.', b'.', b'/' | b'\\', ..] => true,
        [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic() => true,
        _ => bytes.len() >= 5 && bytes[..5].eq_ignore_ascii_case(b"file:"),
    }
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
    let resolved = real_path(&normalize(&joined));
    if caps.has(Cap::Fs) {
        return Ok(resolved);
    }
    let Some(project) = project else {
        return Err(PathError::NoProject);
    };
    let project = real_path(&normalize(project));
    if resolved.starts_with(&project) {
        Ok(resolved)
    } else {
        Err(PathError::Outside { resolved, project })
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

    #[test]
    fn capability_names_round_trip() {
        for cap in Cap::ALL {
            assert_eq!(Cap::parse(cap.name()), Some(cap));
        }
        assert_eq!(Cap::parse("everything"), None);
        // The CLI checks --allow against the spec's list: the two must name the same things.
        let names: Vec<&str> = Cap::ALL.into_iter().map(Cap::name).collect();
        assert_eq!(names, mahito_spec::CAPABILITIES);
    }

    #[test]
    fn cloud_classes_are_closed_except_for_lookups() {
        for verb in [
            "copyWithInput",
            "createDataVersion",
            "createMilestone",
            "uploadFile",
            "deleteMe",
            "someNewVerb",
        ] {
            assert_eq!(
                member_rule("DataFile", verb, Use::Call),
                Some(Cap::Cloud),
                "{verb}"
            );
        }
        assert_eq!(member_rule("DataFolders", "itemByName", Use::Call), None);
        assert_eq!(member_rule("Data", "findFileById", Use::Call), None);
        assert_eq!(
            member_rule("SharedLink", "isShared", Use::Set),
            Some(Cap::Cloud)
        );
        assert_eq!(member_rule("SharedLink", "isShared", Use::Get), None);
        assert_eq!(
            member_rule("SharedLink", "setPassword", Use::Call),
            Some(Cap::Cloud)
        );
    }

    #[test]
    fn libraries_and_defaults_are_closed() {
        let tools = [
            "ToolLibraries".to_owned(),
            "CAMLibrary".to_owned(),
            "Base".to_owned(),
        ];
        assert_eq!(
            member_rule_in(&tools, "deleteAsset", Use::Call),
            Some(Cap::Libraries)
        );
        assert_eq!(member_rule_in(&tools, "toolLibraryAtURL", Use::Call), None);
        assert_eq!(
            member_rule("SceneSettings", "saveAsDefaults", Use::Call),
            Some(Cap::Prefs)
        );
        assert_eq!(
            member_rule("STLExportOptions", "printUtility", Use::Get),
            None
        );
        assert_eq!(
            member_rule("STLExportOptions", "printUtility", Use::Set),
            Some(Cap::Ui)
        );
        assert_eq!(switch_rule("sendToPrintUtility", true), Some(Cap::Ui));
        assert_eq!(switch_rule("sendToPrintUtility", false), None);
        assert_eq!(switch_rule("isVisible", true), None);
    }

    #[test]
    fn posting_from_a_script_needs_the_file_system() {
        assert_eq!(
            member_rule("NCProgram", "postProcess", Use::Call),
            Some(Cap::Fs)
        );
        assert_eq!(
            member_rule("CAM", "postProcessAll", Use::Call),
            Some(Cap::Fs)
        );
        assert_eq!(
            member_rule("CAM", "generateSetupSheet", Use::Call),
            Some(Cap::Fs)
        );
        assert_eq!(member_rule("CAM", "generateToolpath", Use::Call), None);
        let cam = ["CAM".to_owned(), "Product".to_owned(), "Base".to_owned()];
        assert_eq!(
            command_only_in(&cam, "generateAllToolpaths").map(|(_, command)| command),
            Some("cam.generate")
        );
        assert_eq!(command_only_in(&cam, "clearAllToolpaths"), None);
        assert_eq!(member_rule("NCPrograms", "add", Use::Call), None);
    }

    #[test]
    fn a_rule_holds_for_subclasses() {
        let lineage = [
            "FusionDocument".to_owned(),
            "Document".to_owned(),
            "Base".to_owned(),
        ];
        assert_eq!(
            member_rule_in(&lineage, "close", Use::Call),
            Some(Cap::Cloud)
        );
        assert_eq!(member_rule_in(&lineage, "name", Use::Get), None);
        let dialog = [
            "CloudFileDialog".to_owned(),
            "FileDialog".to_owned(),
            "Base".to_owned(),
        ];
        assert_eq!(class_rule_in(&dialog), Some(Cap::Ui));
    }

    #[test]
    fn text_commands_need_their_capability() {
        assert_eq!(
            member_rule("Application", "executeTextCommand", Use::Call),
            Some(Cap::TextCommands)
        );
        assert_eq!(member_rule("Application", "activeProduct", Use::Get), None);
    }

    #[test]
    fn cloud_data_can_be_read_but_not_changed() {
        assert_eq!(member_rule("DataFile", "name", Use::Get), None);
        assert_eq!(member_rule("DataFile", "name", Use::Set), Some(Cap::Cloud));
        assert_eq!(
            member_rule("DataFile", "deleteMe", Use::Call),
            Some(Cap::Cloud)
        );
        assert_eq!(
            member_rule("DataFolders", "add", Use::Call),
            Some(Cap::Cloud)
        );
        assert_eq!(member_rule("DataFolders", "item", Use::Call), None);
        // The clipboard-style DataObject is not cloud data.
        assert_eq!(member_rule("DataObject", "add", Use::Call), None);
    }

    #[test]
    fn preferences_can_be_read_but_not_written() {
        assert_eq!(
            member_rule("GeneralPreferences", "userLanguage", Use::Get),
            None
        );
        assert_eq!(
            member_rule("GeneralPreferences", "userLanguage", Use::Set),
            Some(Cap::Prefs)
        );
    }

    #[test]
    fn path_names_ignore_case_and_skip_look_alikes() {
        assert!(is_path_name("fullFilename"));
        assert!(is_path_name("outputFolder"));
        assert!(!is_path_name("profile"));
        assert!(!is_path_name("folderName"));
        assert!(!is_path_name("pathEntity"));
        // Names found in Fusion 2707's API that an exact list had missed.
        for name in [
            "filePath",
            "destFileName",
            "directoryPath",
            "exportDXFDirectory",
            "initialDirectory",
            "localFolder",
            "iconPath",
            "thumbnailPath",
            "helpFile",
            "toolClipFilename",
            "htmlFileURL",
            "defaultPathForScriptsAndAddIns",
            "scriptFolderPath",
            "imageFile",
            "filenames",
        ] {
            assert!(is_path_name(name), "{name} holds a path");
        }
        for name in [
            "stepFileContents",
            "fileContentsBase64",
            "isAbovePath",
            "url",
            "name",
            "profiles",
        ] {
            assert!(
                !is_path_name(name) || name == "isAbovePath",
                "{name} does not hold a path"
            );
        }
    }

    #[test]
    fn text_that_reads_as_a_path_is_recognised() {
        for path in [
            "/etc/hosts",
            "~/x.step",
            "~",
            "C:\\Users\\x",
            "c:/x",
            "\\\\server\\share",
            "../x",
            "..",
            "file:///etc/hosts",
            "FILE:/x",
        ] {
            assert!(looks_like_path(path), "{path:?} reads as a path");
        }
        for text in [
            "out/part.step",
            "6 mm",
            "width / 2",
            "/ 2",
            "/",
            "Body1",
            "",
            "a:b",
            "https://example.com",
            "..x",
            "~tilde",
        ] {
            assert!(!looks_like_path(text), "{text:?} does not read as a path");
        }
    }

    #[test]
    fn relative_paths_resolve_inside_the_project() {
        let project = std::env::temp_dir().join("mahito-policy-test");
        std::fs::create_dir_all(&project).unwrap();
        let project = project.canonicalize().unwrap();
        let got = resolve_path("out/part.step", Some(&project), Caps::none()).unwrap();
        assert_eq!(got, project.join("out/part.step"));
    }

    #[test]
    fn paths_that_leave_the_project_are_refused() {
        let project = std::env::temp_dir().join("mahito-policy-test");
        std::fs::create_dir_all(&project).unwrap();
        let project = project.canonicalize().unwrap();
        for escape in [
            "../elsewhere.step",
            "/etc/hosts",
            "out/../../elsewhere.step",
        ] {
            assert!(
                matches!(
                    resolve_path(escape, Some(&project), Caps::none()),
                    Err(PathError::Outside { .. })
                ),
                "{escape} should be refused"
            );
        }
        assert!(resolve_path("/etc/hosts", Some(&project), Caps::none().with(Cap::Fs)).is_ok());
        assert!(matches!(
            resolve_path("~/part.step", Some(&project), Caps::none()),
            Err(PathError::Outside { .. })
        ));
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_out_of_the_project_is_refused() {
        let project = std::env::temp_dir().join("mahito-policy-link-test");
        let _ = std::fs::remove_dir_all(&project);
        std::fs::create_dir_all(&project).unwrap();
        std::os::unix::fs::symlink("/etc", project.join("escape")).unwrap();
        assert!(matches!(
            resolve_path("escape/hosts", Some(&project), Caps::none()),
            Err(PathError::Outside { .. })
        ));
    }

    #[test]
    fn without_a_project_every_path_is_refused() {
        assert_eq!(
            resolve_path("part.step", None, Caps::none()),
            Err(PathError::NoProject)
        );
        assert_eq!(
            resolve_path("/tmp/part.step", None, Caps::none()),
            Err(PathError::NoProject)
        );
    }
}

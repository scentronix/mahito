//! Mahito's own scripts. They are written in the language and against the API any script uses,
//! which is what lets one `inspect` serve both hosts. Being part of the program, each has fixed
//! capabilities of its own: a caller can neither add to them nor pass its own script off as one.

use crate::policy::{Cap, Caps};

/// How a script has to be run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// It leaves the design as it is. It may write a file into the project folder.
    Read,
    /// It changes the design, which makes it one step to undo.
    Edit,
    /// It changes the design to get at something, and those changes are thrown away.
    Probe,
    /// It changes the program's state in ways that cannot be taken back as one step.
    Direct,
}

#[derive(Debug)]
pub struct Builtin {
    pub name: &'static str,
    pub mode: Mode,
    /// A function of the parameters and of the services of the engine and the host.
    pub source: &'static str,
    caps: &'static [Cap],
}

impl Builtin {
    pub fn caps(&self) -> Caps {
        self.caps.iter().fold(Caps::none(), |caps, cap| caps.with(*cap))
    }
}

const fn builtin(name: &'static str, mode: Mode, source: &'static str, caps: &'static [Cap]) -> Builtin {
    Builtin { name, mode, source, caps }
}

macro_rules! cam {
    ($part:literal) => {
        concat!("(", include_str!("cam.js"), ")('", $part, "')")
    };
}

/// A script that is also given `find.js`, and whatever else.
macro_rules! finding {
    ($file:literal $(, $more:expr)*) => {
        concat!("(params, S) => (", include_str!($file), ")(params, S, ", include_str!("find.js") $(, ", ", $more)*, ")")
    };
}

const ALL: &[Builtin] = &[
    builtin("inspect", Mode::Read, "ma.inspect", &[]),
    builtin("measure", Mode::Read, "(params) => ({ bodies: ma.measure(params), issues: ma.issues() })", &[]),
    builtin("threads", Mode::Read, "() => ({ threads: ma.threads() })", &[]),
    builtin("construction", Mode::Read, "() => ({ construction: ma.construction() })", &[]),
    builtin("interference", Mode::Read, "() => ({ ...ma.interference(), issues: ma.issues() })", &[]),
    builtin("clearance", Mode::Read, "({ between }) => ({ ...ma.clearance(...between), issues: ma.issues() })", &[]),
    builtin("digest", Mode::Read, "ma.digest", &[]),
    builtin("changes", Mode::Read, "ma.changes", &[]),
    builtin("describe", Mode::Read, "({ target, limit }) => ma.describe(target, limit)", &[]),
    builtin("export", Mode::Read, finding!("export.js"), &[]),
    builtin("preview", Mode::Read, finding!("preview.js"), &[]),
    // The same for one component or body. Fusion then has to hide the rest, and takes that back.
    builtin("preview.alone", Mode::Probe, finding!("preview.js"), &[]),
    // The same with toolpaths, for which Fusion has to change its workspace and what is selected.
    builtin("preview.toolpaths", Mode::Probe, finding!("preview.js", cam!("toolpaths")), &[Cap::Ui]),
    builtin(
        "push",
        Mode::Edit,
        concat!(
            "(params, S) => (",
            include_str!("push.js"),
            ")(params, S, ",
            include_str!("headings.js"),
            ", ",
            include_str!("sheet.js"),
            ")"
        ),
        &[],
    ),
    // Which of the calls that `sheet.js` lists as a preview this program lacks.
    builtin(
        "push.check",
        Mode::Read,
        concat!("() => ({ version: app.version, lacks: (", include_str!("sheet.js"), ")({}).check() })"),
        &[],
    ),
    builtin(
        "pull",
        Mode::Probe,
        concat!(
            "(",
            include_str!("ungrouped.js"),
            ")((params, S) => (",
            include_str!("pull.js"),
            ")(params, S, ",
            include_str!("headings.js"),
            ", ",
            include_str!("sheet_pull.js"),
            "))"
        ),
        &[],
    ),
    builtin("restore", Mode::Direct, include_str!("restore.js"), &[Cap::Cloud]),
    builtin("cam.enable", Mode::Direct, cam!("enable"), &[Cap::Ui]),
    builtin("cam.generate", Mode::Direct, cam!("generate"), &[]),
    builtin("cam.posts", Mode::Read, cam!("posts"), &[]),
    // Posting is closed to scripts because it writes wherever the program says. This one says
    // where, and file paths are held to the project folder whatever a built-in is allowed.
    builtin("cam.post", Mode::Probe, cam!("post"), &[Cap::Fs]),
];

pub fn find(name: &str) -> Option<&'static Builtin> {
    ALL.iter().find(|b| b.name == name)
}

/// The scripts any other script can call, as `ma.inspect(...)`.
pub(crate) fn library() -> &'static str {
    concat!("(", include_str!("report.js"), ")(", include_str!("headings.js"), ")")
}

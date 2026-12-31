//! Every command, once: the command line, the MCP tools and the guide are all made from this.

use serde_json::{Map, Value as Json, json};

use crate::Failure;

/// What a command works on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// A document of Mahito's, on its own modeller.
    Document,
    /// The design open in Fusion.
    Fusion,
}

use Place::{Document, Fusion};

const BOTH: &[Place] = &[Document, Fusion];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Whole,
    Flag,
    /// Several words: `bodies,timeline` on the command line, an array elsewhere.
    Words,
    /// Any JSON value.
    Any,
}

#[derive(Clone, Copy, Debug)]
pub struct Param {
    pub name: &'static str,
    pub kind: Kind,
    pub help: &'static str,
    pub required: bool,
    /// Given without its name on the command line.
    pub positional: bool,
    pub choices: &'static [&'static str],
    /// One more choice that only a document has, and what it is.
    pub ours: Option<(&'static str, &'static str)>,
    /// What it is when left out, for the help.
    pub default: &'static str,
    /// Where it means anything.
    pub places: &'static [Place],
}

const fn param(name: &'static str, kind: Kind, help: &'static str) -> Param {
    Param { name, kind, help, required: false, positional: false, choices: &[], ours: None, default: "", places: BOTH }
}

impl Param {
    /// The one thing the command is about: `ma export plate.step`.
    const fn subject(mut self) -> Param {
        self.positional = true;
        self
    }

    const fn required(mut self) -> Param {
        self.required = true;
        self
    }

    const fn one_of(mut self, choices: &'static [&'static str]) -> Param {
        self.choices = choices;
        self
    }

    const fn and_ours(mut self, choice: &'static str, help: &'static str) -> Param {
        self.ours = Some((choice, help));
        self
    }

    const fn default(mut self, value: &'static str) -> Param {
        self.default = value;
        self
    }

    const fn only(mut self, places: &'static [Place]) -> Param {
        self.places = places;
        self
    }

    /// The name on the command line: `--timeout-ms`.
    pub fn flag(&self) -> String {
        self.name.replace('_', "-")
    }

    pub fn about(&self, places: &[Place]) -> String {
        let mut out = self.help.to_owned();
        if let Some((choice, help)) = self.ours.filter(|_| places.contains(&Document)) {
            let but = if places.contains(&Fusion) { " Not in Fusion." } else { "" };
            out += &format!(" `{choice}`: {help}{but}");
        }
        if !self.default.is_empty() {
            out += &format!(" [default: {}]", self.default);
        }
        out
    }

    pub fn choices_at(&self, places: &[Place]) -> Vec<&'static str> {
        let ours = self.ours.map(|(choice, _)| choice).filter(|_| places.contains(&Document));
        self.choices.iter().copied().chain(ours).collect()
    }

    fn schema(&self, places: &[Place]) -> Json {
        let choices = |mut schema: Json| {
            let choices = self.choices_at(places);
            if !choices.is_empty() {
                schema["enum"] = json!(choices);
            }
            schema
        };
        let mut out = match self.kind {
            Kind::Text => choices(json!({ "type": "string" })),
            Kind::Whole => json!({ "type": "integer" }),
            Kind::Flag => json!({ "type": "boolean" }),
            Kind::Words => json!({ "type": "array", "items": choices(json!({ "type": "string" })) }),
            Kind::Any => json!({}),
        };
        out["description"] = json!(self.about(places));
        out
    }

    /// A value someone gave for this, if it is one this can be.
    fn check(&self, place: Place, value: &Json) -> Result<Json, String> {
        let value = match (self.kind, value) {
            (Kind::Words, Json::String(text)) => json!(text.split(',').map(str::trim).collect::<Vec<_>>()),
            _ => value.clone(),
        };
        let (fits, wanted) = match self.kind {
            Kind::Text => (value.is_string(), "text"),
            Kind::Whole => (value.as_u64().is_some(), "a whole number"),
            Kind::Flag => (value.is_boolean(), "true or false"),
            Kind::Words => (value.as_array().is_some_and(|l| l.iter().all(Json::is_string)), "a list of words"),
            Kind::Any => (true, ""),
        };
        if !fits {
            return Err(format!("{} must be {wanted}.", self.name));
        }
        let words = value.as_array().map_or(std::slice::from_ref(&value), Vec::as_slice);
        // What only a document has is told by the command itself, which knows whether it matters.
        let known = self.choices_at(&[Document]);
        match words.iter().find(|w| !known.is_empty() && !known.iter().any(|c| *w == c)) {
            Some(wrong) => {
                let choices = self.choices_at(&[place]).join(", ");
                Err(format!("{} cannot be {wrong}. It is one of: {choices}.", self.name))
            }
            None => Ok(value),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Command {
    /// `session.new` is `ma fusion session new`.
    pub name: &'static str,
    pub places: &'static [Place],
    pub summary: &'static str,
    /// What there is to know beyond the summary.
    pub details: &'static str,
    pub params: &'static [Param],
    /// As typed after `ma`, or after `ma fusion` for a command that is only there.
    pub examples: &'static [&'static str],
}

const VIEWS: &[&str] = &["iso", "front", "back", "left", "right", "top", "bottom", "current"];

pub const COMMANDS: &[Command] = &[
    Command {
        name: "status",
        places: BOTH,
        summary: "What there is to work on.",
        details: "Without Fusion: the documents in the folder, and whether Fusion can be reached. In Fusion: the open \
                  documents, the sessions, and what is running. Answers at once even while Fusion is busy.",
        params: &[],
        examples: &["status"],
    },
    Command {
        name: "new",
        places: &[Document],
        summary: "Start an empty document.",
        details: "",
        params: &[
            param("file", Kind::Text, "The file to make, such as plate.mahito.").subject().required(),
            param("units", Kind::Text, "The unit a number without one means.").one_of(&["mm", "cm", "m", "in", "ft"]).default("mm"),
        ],
        examples: &["new plate", "new parts/lid.mahito --units in"],
    },
    Command {
        name: "run",
        places: BOTH,
        summary: "Run a script against the design, as one step.",
        details: "The script is JavaScript against the object model of Fusion's API; `ma guide scripting` is the page \
                  to read first. If it throws, the design stays as it was. If it finishes, everything it did is a \
                  single step to undo. The answer has what the script returned (`result`), its `logs`, what \
                  `changed`, and `issues`: features that now have a warning or an error.",
        params: &[
            param("code", Kind::Text, "The script.").required(),
            param("params", Kind::Any, "Values the script reads as ma.params."),
            param("probe", Kind::Flag, "Run to the end and return the result, then throw every change away."),
            param("atomic", Kind::Flag, "Run as one step that rolls back. Off only for what a Fusion command cannot hold, such as opening documents.")
                .default("true").only(&[Fusion]),
            param("preview", Kind::Flag, "Take a picture afterwards, as the preview command does."),
            param("view", Kind::Text, "The side that picture is taken from.").one_of(VIEWS).and_ours("all", "four of them, as for the preview command.").default("iso"),
            param("timeout_ms", Kind::Whole, "How long the script may run.").default("120000"),
        ],
        examples: &[
            "run plate.js",
            "run -e 'return root.bRepBodies.count'",
            "run plate.js --param width=40 --param holes=4 --preview",
            "run risky.js --probe",
        ],
    },
    Command {
        name: "import",
        places: &[Document],
        summary: "Bring in a STEP file as one part, with all its bodies.",
        details: "The document names the file and reads the part from it each time, so the file has to stay as it \
                  is, in the project folder. One from elsewhere is copied beside the document, with --allow fs. \
                  Faces that are flat, cylindrical, conical, spherical or toroidal can be read, others are \
                  refused. What else is in the file is left out, and `left_out` names it, here and in `ma inspect`. \
                  The part number and the description come from a name such as `6661K82_Ball Bearing.STEP`, or \
                  else from the file; a script can set both, as partNumber and description of the component.",
        params: &[param("file", Kind::Text, "The STEP file.").subject().required()],
        examples: &["import parts/motor.step", "import '~/Downloads/6661K82_Ball Bearing.STEP' --allow fs"],
    },
    Command {
        name: "inspect",
        places: BOTH,
        summary: "Describe the design: components, bodies, materials, sketches, construction, parameters, threads, joints, timeline, issues.",
        details: "Lengths are centimetres and angles radians, as everywhere in Fusion's API; what ends in _mm is not. \
                  `issues` lists the features with a warning or an error. `materials` has the mass of all of it, what is \
                  made of what, and the library there is to choose from. `construction` has the planes, axes and points \
                  made for the design. `cam` and `selection` only say something in Fusion.",
        params: &[
            param("what", Kind::Words, "The sections wanted.").subject().default("summary").one_of(&[
                "summary", "components", "bodies", "materials", "sketches", "construction", "parameters", "threads", "joints", "cam", "timeline", "issues", "selection",
            ]),
            param("limit", Kind::Whole, "The most entries per section.").default("100"),
        ],
        examples: &["inspect", "inspect bodies,parameters", "inspect timeline --limit 20"],
    },
    Command {
        name: "measure",
        places: BOTH,
        summary: "Measure every body: volume, area, material, mass in kg, centre of mass, extent, and its faces and edges by kind.",
        details: "The same in both programs for the same shape, but for some edges: Fusion divides those that cross \
                  the seam of a cylinder or a torus. `issues` lists the \
                  features with a warning or an error: one with an error is not in the bodies.",
        params: &[],
        examples: &["measure"],
    },
    Command {
        name: "interference",
        places: BOTH,
        summary: "List every pair of bodies that overlap, with the volume they have in common.",
        details: "Bodies count where they stand in the assembly, joints included, and hidden ones as well. Those that \
                  only touch do not overlap. Volumes are cubic centimetres. One is null, with a `reason`, if the two do \
                  overlap but by too little to tell how much. `not_checked` names what could not be worked out, and \
                  why: whether those overlap is not known. `issues` lists the features with a warning or an error: \
                  what one with an error should have made is not compared.",
        params: &[],
        examples: &["interference"],
    },
    Command {
        name: "clearance",
        places: BOTH,
        summary: "Measure the smallest distance between two bodies or components.",
        details: "`at` has the point on each where they are nearest. All of it is in centimetres. The distance is 0 if the \
                  two touch, and also if they overlap; `overlap` tells which, or is null with a `reason` if that \
                  could not be worked out. `volume` is what they have in common. It is null, with a `reason`, if they \
                  do overlap but not all of it could be told. Hidden bodies count as well. `issues` lists the features \
                  with a warning or an error.",
        params: &[
            param("between", Kind::Words, "The two, by the names `measure` gives (lid:1/Body1), or a component (lid:1, or lid if there is one).")
                .subject().required(),
        ],
        examples: &["clearance lid:1/Body1,base:1/Body1", "clearance lid,base"],
    },
    Command {
        name: "preview",
        places: BOTH,
        summary: "Take a picture of the design, as a PNG.",
        details: "It goes to .mahito/previews in the project folder unless `out` says otherwise, where the next one \
                  of the same view replaces it. The axes in the corner are X red, Y green, Z blue. The bar \
                  at the bottom right is a length to measure by: Fusion's pictures have none, nor have those of less \
                  than 180 x 120 pixels. `issues` lists the features with a warning or an error: one with an error \
                  is not in the picture. With `setup` or `operation` the answer has the `operations` whose \
                  toolpaths are in it, and as `left_out` those that are suppressed or have no valid one.",
        params: &[
            param("view", Kind::Text, "The side to look from.").one_of(VIEWS).default("iso")
                .and_ours("all", "front, top, right and iso in one picture, laid out like a drawing, the three flat ones at one scale. Under 360 x 240 pixels they have no names and no bar."),
            param("component", Kind::Text, "Show only this component, with what is in it. If it is placed several times, the first one."),
            param("body", Kind::Text, "Show only the body of this name, or all of that name in one component. Name the component too if several have one."),
            param("setup", Kind::Text, "Show the toolpaths of this setup, on the part as it is after them. Needs Fusion."),
            param("operation", Kind::Text, "Show the toolpath of this operation. Needs Fusion."),
            param("width", Kind::Whole, "In pixels.").default("1280"),
            param("height", Kind::Whole, "In pixels.").default("960"),
            param("out", Kind::Text, "The file to write, inside the project folder."),
        ],
        examples: &["preview", "preview --view all", "preview --view top --out shots/top.png", "preview --component lid"],
    },
    Command {
        name: "export",
        places: BOTH,
        summary: "Write the design, or one component of it, to a file.",
        details: "Mahito's own modeller writes step, stl and 3mf, and dxf, which Fusion does not. Fusion also writes f3d (its own archive, with the \
                  timeline), iges, sat, smt, obj and usdz: `ma push` first, then `ma fusion export`. `issues` lists the \
                  features with a warning or an error. The file is written all the same, without those that have \
                  an error. `suppliers` names the parts in it that are made from a supplier's file.",
        params: &[
            param("out", Kind::Text, "The file to write, inside the project folder.").subject().required(),
            param("format", Kind::Text, "The format, if the file's name does not say it.")
                .one_of(&["f3d", "step", "iges", "sat", "smt", "stl", "3mf", "obj", "usdz"])
                .and_ours("dxf", "a flat face as seen from outside the body, or a sketch without its construction curves. For cutting, at 1:1 in millimetres."),
            param("component", Kind::Text, "The component to export, if it is not the whole design."),
            param("body", Kind::Text, "For dxf: the body it is of, if the design or the component has several.").only(&[Document]),
            param("view", Kind::Text, "For dxf: the side the face looks to, in the body's own component. Left out, it is the largest.")
                .one_of(&["front", "back", "left", "right", "top", "bottom"]).only(&[Document]),
            param("sketch", Kind::Text, "For dxf: write this sketch.").only(&[Document]),
        ],
        examples: &["export out/plate.step", "export out/lid.stl --component lid", "export out/plate.dxf --view top"],
    },
    Command {
        name: "describe",
        places: BOTH,
        summary: "Look up the API: a class, one member of it, or a word to search for.",
        details: "Without Fusion this is the part of Fusion's API that Mahito's own modeller has. With it, it is all \
                  of the API of the Fusion that is running, with its documentation.",
        params: &[
            param("target", Kind::Text, "A class (Sketches), a member (ExtrudeFeatures.createInput) or a word.").subject().required(),
            param("limit", Kind::Whole, "The most matches for a word.").default("40"),
        ],
        examples: &["describe Sketches", "describe ExtrudeFeatures.createInput", "describe fillet"],
    },
    Command {
        name: "undo",
        places: BOTH,
        summary: "Take the last steps back.",
        details: "Each `run` that changed something is one step. In Fusion the person's own steps count too: it has \
                  one history for each document. The answer has what `changed`, and `issues` as `run` has them.",
        params: &[param("steps", Kind::Whole, "How many.").default("1")],
        examples: &["undo", "undo --steps 3"],
    },
    Command {
        name: "redo",
        places: BOTH,
        summary: "Do the steps again that were taken back.",
        details: "",
        params: &[param("steps", Kind::Whole, "How many.").default("1")],
        examples: &["redo"],
    },
    Command {
        name: "history",
        places: &[Document],
        summary: "List the document's steps, and which one it is at.",
        details: "The steps are kept beside the document in .mahito/history. An edit made by hand counts as a step.",
        params: &[],
        examples: &["history"],
    },
    Command {
        name: "diff",
        places: &[Document],
        summary: "Compare two steps: what happened to the shape, and to what it is made from.",
        details: "Compares the last step with the one before it. One number compares that step with the document as it \
                  is now, and two compare those steps. Nothing is changed, and no step is added. `bodies` has those \
                  that were added, removed or `changed`, with what they measured before and after, and the volume \
                  that was added and that was removed, each with the box it is in: a hole that moved shows there. \
                  `before` and `after` have `material` and `mass_kg` too where it is made of something else. \
                  One that is the same, by what `ma verify` calls the same and by the name of its material, is only \
                  counted. `same` says that all of them are, though names, part numbers and descriptions may differ. \
                  `components` has the part numbers and descriptions that are others now. `features`, `sketches`, \
                  `parameters` and `materials` have what was changed itself, not what only followed from that. \
                  `issues` lists the features with a warning or an error in the later step. A `problem` is something \
                  that could not be compared, and why.",
        params: &[
            param("from", Kind::Whole, "The step to compare from, as `history` numbers them.").subject().default("the one before the other"),
            param("to", Kind::Whole, "The step to compare it with.").subject().default("the document as it is now"),
            param("preview", Kind::Flag, "Take a picture too: the later step faint, with what was added in blue and what was removed in orange. What one body lost and another got has no colour; a body that came to lie in another has."),
            param("view", Kind::Text, "The side that picture is taken from.").one_of(VIEWS).and_ours("all", "four of them, as for the preview command.").default("iso"),
            param("out", Kind::Text, "The file for the picture, inside the project folder. With this or `view` there is one also without `preview`."),
        ],
        examples: &["diff", "diff 3", "diff 3 5", "diff --preview --view all"],
    },
    Command {
        name: "push",
        places: &[Document],
        summary: "Rebuild the document in Fusion as a native design, with its timeline.",
        details: "Opens a new design in Fusion and makes every parameter, sketch, feature, component and joint there \
                  with the names and expressions they have here, so that a person can go on editing it. Then it \
                  measures both and says whether the shapes, threads, densities, part numbers, descriptions, planes, axes \
                  and points are the same. The new design belongs to a session with the document's name (or --session).",
        params: &[],
        examples: &["push", "push -d plate.mahito"],
    },
    Command {
        name: "pull",
        places: &[Document],
        summary: "Read a design from Fusion into a document.",
        details: "Reads the design in front in Fusion, or the session's, feature by feature. It goes into the document \
                  named with --document, or the one the design was pushed from, as one step to undo; otherwise into \
                  a new document. A part that was imported there gets a STEP file beside the document, which \
                  `files` names and .gitignore leaves out. A design with something Mahito's own modeller does not \
                  have is refused, and the answer lists what that is. So is a pull into a document with something \
                  in it, unless it is as it was last pushed or pulled and what comes back is the `same`, and into \
                  one that only has the design's name and is not known to be this design.",
        params: &[param("overwrite", Kind::Flag, "Replace the document all the same.")],
        examples: &["pull", "pull -d plate.mahito -s plate", "pull --overwrite"],
    },
    Command {
        name: "verify",
        places: &[Document],
        summary: "Compare the document's shapes, threads, densities, part numbers, planes, axes and points with those of the design in Fusion.",
        details: "Measures every body and every face in both, reads every thread, the density of each body, every part \
                  number and description, and every construction plane, axis and point, and lists what differs.",
        params: &[],
        examples: &["verify"],
    },
    Command {
        name: "session.new",
        places: &[Fusion],
        summary: "Open an empty design and give it a session.",
        details: "A session is a name for one open document. Commands with --session go to that document, whichever \
                  one the person has in front. The name is kept with the document, for after a restart of Fusion \
                  if the document is saved.",
        params: &[
            param("name", Kind::Text, "The session's name.").subject().required(),
            param("units", Kind::Text, "The design's unit of length.").one_of(&["mm", "cm", "m", "in", "ft"]),
        ],
        examples: &["session new bracket"],
    },
    Command {
        name: "session.attach",
        places: &[Fusion],
        summary: "Give a document that is open a session.",
        details: "The name is written on the document, which marks it as changed. If another document had it, the \
                  session moves.",
        params: &[
            param("name", Kind::Text, "The session's name.").subject().required(),
            param("document", Kind::Text, "The document's name, or its place in `status` as #2. The one in front when left out."),
        ],
        examples: &["session attach bracket", "session attach bracket --document '#2'"],
    },
    Command {
        name: "session.close",
        places: &[Fusion],
        summary: "Forget a session. Its document stays open.",
        details: "The name is taken off the document, which marks it as changed. One that is not open now, or not \
                  saved afterwards, still has it when it is opened again.",
        params: &[param("name", Kind::Text, "The session's name.").subject().required()],
        examples: &["session close bracket"],
    },
    Command {
        name: "snapshot.save",
        places: &[Fusion],
        summary: "Keep a copy of the Fusion design as it is now, to come back to.",
        details: "A Fusion archive with the timeline, in .mahito/snapshots of the project folder. Nothing goes to the \
                  cloud. Undo covers the last steps, a snapshot the rest.",
        params: &[
            param("name", Kind::Text, "A name to find it by.").subject(),
            param("note", Kind::Text, "What state this is, in a sentence."),
        ],
        examples: &["snapshot save before-fillets"],
    },
    Command {
        name: "snapshot.list",
        places: &[Fusion],
        summary: "List the snapshots of this project, newest first.",
        details: "",
        params: &[],
        examples: &["snapshot list"],
    },
    Command {
        name: "snapshot.restore",
        places: &[Fusion],
        summary: "Open a snapshot as a new document.",
        details: "Nothing is overwritten: it opens beside the document it was taken from, unsaved and in front. A \
                  named session moves to it.",
        params: &[param("name", Kind::Text, "The snapshot's name or id, or latest.").subject().required()],
        examples: &["snapshot restore before-fillets", "snapshot restore latest"],
    },
    Command {
        name: "cam.enable",
        places: &[Fusion],
        summary: "Give the document its manufacturing data, so that scripts have `cam`.",
        details: "A design has none until the Manufacture workspace is first opened on it. This opens it once and goes \
                  back. It does nothing if the data is there.",
        params: &[],
        examples: &["cam enable"],
    },
    Command {
        name: "cam.generate",
        places: &[Fusion],
        summary: "Compute toolpaths and wait for them.",
        details: "Only those that are missing or out of date, unless `all` is set. The answer has every operation it \
                  covered, with the state of its toolpath, Fusion's warning or error, and the machining time.",
        params: &[
            param("setup", Kind::Text, "Only this setup's operations."),
            param("operation", Kind::Text, "Only this operation."),
            param("all", Kind::Flag, "Compute those again that are still valid."),
            param("timeout_ms", Kind::Whole, "How long to wait.").default("600000"),
        ],
        examples: &["cam generate", "cam generate --operation 'face top' --all"],
    },
    Command {
        name: "cam.posts",
        places: &[Fusion],
        summary: "Search Fusion's post processors by name and vendor.",
        details: "",
        params: &[
            param("query", Kind::Text, "Words to look for: a control or a maker of machines.").subject(),
            param("limit", Kind::Whole, "The most listed.").default("40"),
        ],
        examples: &["cam posts grbl"],
    },
    Command {
        name: "cam.post",
        places: &[Fusion],
        summary: "Turn a setup into NC code, in a file inside the project folder.",
        details: "Every operation of the setup needs a valid toolpath first. Nothing is opened, and nothing is added to \
                  the document.",
        params: &[
            param("post", Kind::Text, "The post processor's name, as `cam posts` lists it.").subject().required(),
            param("setup", Kind::Text, "The setup, if there are several."),
            param("name", Kind::Text, "The program's name or number, and the file's.").default("1001"),
            param("out", Kind::Text, "The folder for the file.").default("nc"),
        ],
        examples: &["cam post fanuc", "cam post grbl --setup top --name bracket --out nc/op1"],
    },
];

/// What each group of dotted commands is for.
pub const GROUPS: &[(&str, &str)] = &[
    ("session", "Names for the open documents commands work on"),
    ("snapshot", "Copies of the design to come back to"),
    ("cam", "Manufacturing: toolpaths and NC code"),
];

impl Command {
    pub fn at(&self, place: Place) -> bool {
        self.places.contains(&place)
    }

    pub fn params_at(&self, place: Place) -> impl Iterator<Item = &'static Param> {
        self.params.iter().filter(move |p| p.places.contains(&place))
    }

    /// The examples, without those of a choice that is not there.
    pub fn examples_at(&self, place: Place) -> impl Iterator<Item = &'static str> {
        let not_there = move |example: &str| {
            let mut ours = self.params.iter().filter_map(|p| Some(format!("--{} {}", p.flag(), p.ours?.0)));
            place == Fusion && ours.any(|ours| example.contains(&ours))
        };
        self.examples.iter().copied().filter(move |example| !not_there(example))
    }

    /// The parameters as a JSON schema.
    pub fn schema(&self, places: &[Place]) -> Json {
        let params: Vec<&Param> = self.params.iter().filter(|p| p.places.iter().any(|a| places.contains(a))).collect();
        let properties: Map<String, Json> = params.iter().map(|p| (p.name.to_owned(), p.schema(places))).collect();
        let required: Vec<&str> = params.iter().filter(|p| p.required).map(|p| p.name).collect();
        json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false })
    }

    /// The parameters someone gave, checked against what the command takes.
    pub fn check(&self, place: Place, given: &Map<String, Json>) -> Result<Map<String, Json>, Failure> {
        let wrong = |message: String| Failure::new("BAD_PARAMS", format!("{}: {message}", self.name));
        let known: Vec<&Param> = self.params_at(place).collect();
        let mut out = Map::new();
        for (name, value) in given.iter().filter(|(_, value)| !value.is_null()) {
            let Some(param) = known.iter().find(|p| p.name == name) else {
                let names: Vec<&str> = known.iter().map(|p| p.name).collect();
                let takes = if names.is_empty() { "nothing".to_owned() } else { names.join(", ") };
                return Err(wrong(format!("there is no parameter '{name}'.")).hint(format!("It takes: {takes}.")));
            };
            out.insert(name.clone(), param.check(place, value).map_err(wrong)?);
        }
        match known.iter().find(|p| p.required && !out.contains_key(p.name)) {
            Some(missing) => Err(wrong(format!("it needs {}.", missing.name)).hint(missing.help)),
            None => Ok(out),
        }
    }
}

pub fn find(place: Place, name: &str) -> Result<&'static Command, Failure> {
    let known = COMMANDS.iter().find(|c| c.name == name);
    if let Some(command) = known.filter(|c| c.at(place)) {
        return Ok(command);
    }
    let failure = Failure::new("UNKNOWN_COMMAND", format!("There is no command '{name}' here."));
    Err(match known {
        Some(_) if place == Document => failure.hint("It is one of Fusion's: `ma fusion ...`, or \"in\": \"fusion\"."),
        Some(_) => failure.hint("It works on Mahito's own documents, not in Fusion."),
        None => failure.hint("`ma guide commands` lists them."),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_in_order() {
        for (i, command) in COMMANDS.iter().enumerate() {
            assert!(COMMANDS[..i].iter().all(|other| other.name != command.name), "{} is there twice", command.name);
            assert!(command.summary.ends_with('.') && !command.examples.is_empty(), "{}", command.name);
            let subjects = if command.name == "diff" { 2 } else { 1 };
            assert!(command.params.iter().filter(|p| p.positional).count() <= subjects, "{}", command.name);
            if let Some((group, _)) = command.name.split_once('.') {
                assert!(GROUPS.iter().any(|(name, _)| *name == group), "{group}");
                assert_eq!(command.places, [Fusion]);
            }
        }
    }

    #[test]
    fn parameters_are_checked() {
        let given = |json: Json| json.as_object().cloned().unwrap_or_default();
        let inspect = find(Document, "inspect").unwrap();
        let checked = inspect.check(Document, &given(json!({ "what": "bodies, timeline", "limit": null }))).unwrap();
        assert_eq!(checked["what"], json!(["bodies", "timeline"]));
        assert_eq!(checked.len(), 1);
        for (wrong, says) in [
            (json!({ "what": ["nose"] }), "cannot be \"nose\""),
            (json!({ "limit": "many" }), "must be a whole number"),
            (json!({ "limits": 3 }), "no parameter 'limits'"),
        ] {
            let failure = inspect.check(Document, &given(wrong)).unwrap_err();
            assert_eq!(failure.code, "BAD_PARAMS");
            assert!(failure.message.contains(says), "{}", failure.message);
        }
        let run = find(Fusion, "run").unwrap();
        assert!(run.check(Fusion, &Map::new()).unwrap_err().message.contains("needs code"));
        assert!(run.check(Fusion, &given(json!({ "code": "", "atomic": false }))).is_ok());
        assert!(run.check(Document, &given(json!({ "code": "", "atomic": false }))).is_err());
        // Four views in one picture are only had from a document, and only told of there.
        for name in ["run", "preview"] {
            let command = find(Fusion, name).unwrap();
            let view = command.params.iter().find(|p| p.name == "view").unwrap();
            assert!(view.choices_at(&[Document]).contains(&"all") && !view.choices_at(&[Fusion]).contains(&"all"));
            assert!(view.about(&[Document]).contains("`all`") && !view.about(&[Fusion]).contains("all"));
            assert!(command.examples_at(Fusion).all(|e| !e.contains("--view all")));
        }
        assert_eq!(find(Document, "cam.post").unwrap_err().code, "UNKNOWN_COMMAND");
    }
}

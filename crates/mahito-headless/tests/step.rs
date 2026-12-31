//! STEP files in a document: imported, built on, gone and changed.

use std::path::PathBuf;
use std::sync::Arc;

use mahito_headless::{Headless, Project, written};
use mahito_kernel::{Frame, V3, v3};
use mahito_model::eval::Body;
use mahito_model::place::Axes;
use mahito_model::units::Units;
use mahito_model::{Document, Files, Model};
use mahito_script::{Host, Job, Options, builtins, execute};
use serde_json::{Value as Json, json};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("mahito-step-{name}-{}", std::process::id()));
        std::fs::create_dir_all(path.join("parts")).unwrap();
        Folder(path)
    }

    fn files(&self) -> Files {
        Files::new(Project::new(&self.0, &self.0.join("test.mahito")))
    }

    fn open(&self, name: &str) -> Arc<Headless> {
        let model = Model::in_folder(Document::new(name, Units::Millimetres), self.files()).unwrap();
        Arc::new(Headless::new(model, false))
    }

    fn try_run(&self, host: &Arc<Headless>, script: &str) -> Json {
        let host: Arc<dyn Host> = host.clone();
        let options = Options { project: Some(self.0.clone()), ..Options::default() };
        let script = format!("{}\n{IMPORT}\n{script}", include_str!("../../../parity/lib.js"));
        execute(&host, Job::Script(&script), &options)
    }

    fn run(&self, host: &Arc<Headless>, script: &str) -> Json {
        let mut report = self.try_run(host, script);
        assert!(report["ok"] == true, "{}", report["error"]);
        report["result"].take()
    }

    /// A round flange with a hole, and a pin of another body in it, as a file of Mahito's own.
    fn motor(&self, name: &str, height: f64) {
        let script = format!(
            "const s = sketch(); circle(s, 0, 0, 2); circle(s, 0, 0, 0.5)
             extrude(s.profiles.toArray().find((p) => p.profileLoops.count === 2), {height}).bodies.item(0).name = 'Flange'
             rod(0, 0, 0.5, 3).bodies.item(0).name = 'Shaft'
             design.exportManager.execute(design.exportManager.createSTEPExportOptions('parts/{name}', root))"
        );
        self.run(&self.open("Motor"), &script);
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const IMPORT: &str = "const bring = (file, target = root) => {
  const m = app.importManager
  return m.importToTarget2(m.createSTEPImportOptions(file), target).item(0)
}";

#[test]
fn a_part_is_built_on() {
    let here = Folder::new("built");
    here.motor("6661K82_Small Motor.step", 1.0);
    let host = here.open("frame");
    let made = here.run(
        &host,
        "const part = bring('parts/6661K82_Small Motor.step'), c = part.component, [flange, shaft] = c.bRepBodies.toArray()
         // A sketch on a face of it, a cut, a hole and a joint.
         const top = flat(flange, 'z', true), s = c.sketches.add(top)
         const at = s.modelToSketchSpace(point(1.3, 0, 1))
         s.sketchCurves.sketchCircles.addByCenterRadius(at, 0.2)
         const inner = s.profiles.toArray().sort((a, b) => area(a) - area(b))[0]
         c.features.extrudeFeatures.addSimple(inner, value(-1), CUT)
         const plate = root.occurrences.addNewComponent(C.Matrix3D.create()), p = plate.component
         const q = p.sketches.add(p.xYConstructionPlane); q.sketchCurves.sketchCircles.addByCenterRadius(point(5, 0, 0), 1)
         p.features.extrudeFeatures.addSimple(q.profiles.item(0), value(1), NEW)
         const rim = (o, i) => o.bRepBodies.item(i).edges.toArray().find((e) => e.geometry.curveType === C.Curve3DTypes.Circle3DCurveType)
         const side = (e) => F.JointGeometry.createByCurve(e, F.JointKeyPointTypes.CenterKeyPoint)
         root.joints.add(root.joints.createInput(side(rim(plate, 0)), side(rim(part, 1))))
         return { name: c.name, number: c.partNumber, about: c.description, bodies: [flange.name, shaft.name], volume: flange.volume,
           shaft: shaft.volume, timeline: design.timeline.count, base: design.timeline.item(1).name, kind: design.timeline.item(1).entity.objectType }",
    );
    let pi = std::f64::consts::PI;
    let near = |value: &Json, wanted: f64| assert!((value.as_f64().unwrap() - wanted).abs() < 1e-9, "{value} {wanted}");
    near(&made["volume"], pi * (4.0 - 0.25 - 0.04));
    near(&made["shaft"], pi * 0.75);
    assert_eq!(
        (&made["name"], &made["number"], &made["about"]),
        (&json!("Motor"), &json!("6661K82"), &json!("Small Motor"))
    );
    assert_eq!(made["bodies"], json!(["Flange", "Shaft"]));
    assert_eq!((&made["timeline"], &made["base"]), (&json!(8), &json!("Base Feature1")));
    assert_eq!(made["kind"], "adsk::fusion::BaseFeature");

    // The document names the file, and only this Mahito and later ones read it.
    let model = host.model();
    assert!(model.first_issue().is_none(), "{:?}", model.first_issue());
    let doc = serde_json::from_str::<Json>(&model.doc.to_json()).unwrap();
    assert_eq!((&doc["mahito"], &doc["timeline"][1]["file"]), (&json!(5), &json!("parts/6661K82_Small Motor.step")));
    // What was worked out in steps is what the text works out to, and what is kept of it.
    let text = model.doc.to_json();
    let afresh = model.afresh().unwrap().packed().unwrap();
    let whole = Model::in_folder(Document::from_json(&text).unwrap(), here.files()).unwrap();
    assert_eq!(whole.packed().unwrap(), afresh);
    assert_eq!(Model::unpacked(&text, &afresh).unwrap().with_files(here.files()).packed().unwrap(), afresh);
}

/// It is not read from the file: the part is of what the component it comes in is of.
#[test]
fn a_part_is_of_the_material_of_its_component() {
    let here = Folder::new("material");
    here.motor("motor.step", 1.0);
    let host = here.open("frame");
    let made = here.run(
        &host,
        "const listed = app.materialLibraries.itemByName('Mahito').materials
         const lid = root.occurrences.addNewComponent(C.Matrix3D.create()).component; lid.material = listed.itemByName('PLA')
         const all = [bring('parts/motor.step'), bring('parts/motor.step', lid)].map((o) => o.component)
         all[1].bRepBodies.item(1).material = listed.itemByName('Copper')
         return all.map((c) => c.bRepBodies.toArray().map((b) => b.material.name))",
    );
    assert_eq!(made, json!([["Steel", "Steel"], ["PLA", "Copper"]]));
    // So it is in the text.
    let text = host.model().doc.to_json();
    let whole = Model::in_folder(Document::from_json(&text).unwrap(), here.files()).unwrap();
    let of: Vec<_> = whole.bodies().iter().map(|b| whole.doc.material_of(&b.id)).collect();
    assert_eq!(of, ["Steel", "Steel", "PLA", "Copper"]);
}

#[test]
fn a_file_that_is_not_what_it_was_leaves_the_part_out() {
    let here = Folder::new("lost");
    here.motor("6661K82_Motor.step", 1.0);
    let host = here.open("frame");
    here.run(&host, "bring('parts/6661K82_Motor.step'); box(5, 5, 6, 6, 1)");
    let text = host.model().doc.to_json();
    let open = || {
        let files = here.files();
        let doc = Document::from_json(&text).unwrap();
        let state = files.state(&doc);
        (Model::in_folder(doc, files).unwrap(), state)
    };
    let (whole, state) = open();
    assert_eq!((whole.bodies().len(), whole.first_issue()), (3, None));

    // Version control may end its lines another way.
    let path = here.0.join("parts/6661K82_Motor.step");
    let step = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, step.replace('\n', "\r\n")).unwrap();
    assert_eq!((open().0.first_issue(), open().1), (None, state.clone()));

    here.motor("6661K82_Motor.step", 1.5);
    let (changed, other) = open();
    let issue = changed.first_issue().unwrap();
    assert_eq!((issue.code, changed.bodies().len()), ("MISSING_FILE", 1), "the rest is there");
    assert_eq!(issue.message, "parts/6661K82_Motor.step is no longer the file that was imported.");
    assert!(other != state && changed.packed().is_some());

    std::fs::remove_file(&path).unwrap();
    let (gone, none) = open();
    assert_eq!((gone.bodies().len(), none.as_str()), (1, "-\n"));
    assert_eq!(gone.first_issue().unwrap().message, "parts/6661K82_Motor.step cannot be read: there is no such file.");
}

/// A cut keeps to the bodies it was made on. An imported one is the same body whenever its file is read.
#[test]
fn a_cut_keeps_to_the_imported_bodies_it_was_made_on() {
    let here = Folder::new("listed");
    here.motor("motor.step", 1.0);
    let host = here.open("frame");
    let volumes = "return part.bRepBodies.toArray().map((b) => +(b.volume / Math.PI).toFixed(9))";
    let part = "const part = root.occurrences.item(0).component";
    let made = here.run(
        &host,
        &format!(
            "bring('parts/motor.step'); {part}
             const s = part.sketches.add(part.xYConstructionPlane); circle(s, 1.2, 0, 0.1)
             const input = part.features.extrudeFeatures.createInput(s.profiles.item(0), CUT)
             input.setDistanceExtent(false, value('2 mm')); input.participantBodies = [part.bRepBodies.item(0)]
             part.features.extrudeFeatures.add(input).name = 'Cut'
             {volumes}"
        ),
    );
    assert_eq!(made, json!([3.748, 0.75]));
    let text = host.model().doc.to_json();
    let listed = |text: &str| {
        let doc: Json = serde_json::from_str(text).unwrap();
        doc["timeline"].as_array().unwrap().last().unwrap()["bodies"].clone()
    };
    assert_eq!(listed(&text), json!(["f2:0"]));
    let path = here.0.join("parts/motor.step");
    let step = std::fs::read(&path).unwrap();
    let open = |text: &str| {
        let doc = Document::from_json(text).unwrap();
        Arc::new(Headless::new(Model::in_folder(doc, here.files()).unwrap(), false))
    };
    let (read, _) = Model::from_outline_in(&host.model().outline(), here.files()).unwrap();
    assert_eq!(listed(&read.doc.to_json()), json!(["f2:0"]), "also after a pull");
    // Without the file it stands on nothing. Once that is back, so is the cut.
    std::fs::remove_file(&path).unwrap();
    let gone = open(&text);
    assert_eq!(gone.model().bodies().len(), 0);
    let saved = gone.model().doc.to_json();
    assert_eq!(saved, text, "nothing of it is forgotten");
    std::fs::write(&path, step).unwrap();
    let back = open(&saved);
    assert_eq!(here.run(&back, &format!("{part}; {volumes}")), made);
    // Deeper it still leaves the shaft alone.
    let deeper = "design.allParameters.toArray().find((p) => p.expression === '2 mm').expression = '5 mm'";
    assert_eq!(here.run(&back, &format!("{part}; {deeper}; {volumes}")), json!([3.745, 0.75]));
    assert_eq!(listed(&back.model().doc.to_json()), json!(["f2:0"]));
}

#[test]
fn a_supplier_is_named_when_its_file_is_gone() {
    let here = Folder::new("supplier");
    here.motor("6661K82_Motor.step", 1.0);
    let path = here.0.join("parts/6661K82_Motor.step");
    let step = std::fs::read_to_string(&path).unwrap();
    // Only its author makes it one of theirs.
    let from = step.find("FILE_NAME").unwrap();
    let to = from + step[from..].find(';').unwrap();
    let named = "FILE_NAME('6661K82','2024-01-01T00:00:00',('McMaster-Carr'),(''),'','','')";
    std::fs::write(&path, format!("{}{named}{}", &step[..from], &step[to..])).unwrap();
    let host = here.open("frame");
    here.run(&host, "bring('parts/6661K82_Motor.step')");
    std::fs::remove_file(&path).unwrap();
    let model = Model::in_folder(Document::from_json(&host.model().doc.to_json()).unwrap(), here.files()).unwrap();
    assert_eq!(
        model.first_issue().unwrap().message,
        "parts/6661K82_Motor.step cannot be read: there is no such file. It is 6661K82 from McMaster-Carr: download it there."
    );
}

#[test]
fn what_cannot_be_imported_changes_nothing() {
    let here = Folder::new("refused");
    let host = here.open("frame");
    let before = host.model().doc.to_json();
    std::fs::write(here.0.join("parts/broken.step"), "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n#1=(").unwrap();
    std::fs::write(here.0.join("parts/picture.png"), "PNG").unwrap();
    for (file, code) in [
        ("parts/none.step", "FILE_ERROR"),
        ("parts", "FILE_ERROR"),
        ("parts/broken.step", "MODEL_ERROR"),
        ("parts/picture.png", "MODEL_ERROR"),
        ("../elsewhere.step", "OUTSIDE_PROJECT"),
    ] {
        let script =
            format!("try {{ bring('{file}') }} catch (e) {{ return e.code ?? e.message }}\nreturn 'it worked'");
        let report = here.try_run(&host, &script);
        assert_eq!(report["result"], code, "{file}: {report:#}");
        assert_eq!(host.model().doc.to_json(), before, "{file}");
    }
    // A script with `fs` gets as far as this.
    let error = here.files().import("../elsewhere.step").unwrap_err();
    assert_eq!(error.code, "OUTSIDE_PROJECT", "{error}");
}

#[test]
fn every_component_has_a_number_and_a_description() {
    let here = Folder::new("numbers");
    let host = here.open("frame");
    let told = here.run(
        &host,
        "const lid = root.occurrences.addNewComponent(C.Matrix3D.create()).component
         lid.partNumber = ' L-1 '; lid.description = 'The lid'; root.partNumber = 'A-1'
         lid.partNumber = ''
         return [root, lid].map((c) => [c.partNumber, c.description])",
    );
    assert_eq!(told, json!([["A-1", ""], ["L-1", "The lid"]]));
    assert!(host.model().doc.to_json().contains("\"mahito\": 5"));
}

/// Runs `push` and then `pull` on the scripted Fusion in `fusion.js`. `between` is what happens there in between.
fn there_and_back(here: &Folder, outline: &Json, between: &str) -> Json {
    let source = |name| builtins::find(name).unwrap().source;
    let bodies = outline["timeline"].as_array().unwrap().iter().flat_map(|f| f["bodies"].as_array()).flatten();
    let measures: Vec<&Json> = bodies.collect();
    let script = format!(
        "const {{ outline, measures }} = ma.params, fusion = ({})(measures)
         const there = (adsk, design, root, point) => ({{ push: ({}\n), pull: ({}\n) }})
         const {{ push, pull }} = there(fusion.adsk, fusion.design, fusion.root, fusion.point)
         const pushed = push({{ outline, stamp: {{ document: 'frame.mahito', content: 'sum' }} }}), {{ log, design, root }} = fusion
         {between}
         return {{ pushed, log, pulled: pull() }}",
        include_str!("fusion.js"),
        source("push"),
        source("pull"),
    );
    let host: Arc<dyn Host> = here.open("fusion");
    let params = json!({ "outline": outline, "measures": measures });
    execute(&host, Job::Script(&script), &Options { params, ..Options::default() })
}

/// An imported part gets to Fusion by its faces. What was asked of Fusion there says the same body, and the
/// pull has the file it came from.
#[test]
fn an_imported_part_goes_to_fusion_and_back() {
    let here = Folder::new("fusion");
    // With every surface, a tip, a hollow, a ring without edges, and holes that meet in free-form edges.
    let script = "
        const spin = (draw, name, axis = root.zConstructionAxis) => {
          const s = sketch(XZ), at = (x, z) => s.modelToSketchSpace(point(x, 0, z)); draw(s, at)
          const input = root.features.revolveFeatures.createInput(prof(s), axis, NEW); input.setAngleExtent(false, value('360 deg'))
          root.features.revolveFeatures.add(input).bodies.item(0).name = name
        }
        const path = (points) => (s, at) => points.forEach((p, i) => line(s, at(...p), at(...points[(i + 1) % points.length])))
        spin(path([[0, 0], [2, 0], [0, 3]]), 'Tip')
        spin(path([[10, 0], [12, 0], [11, 1], [10, 1]]), 'Dish')
        spin((s, at) => s.sketchCurves.sketchCircles.addByCenterRadius(at(20, 0), 1), 'Ring')
        const block = box(30, 0, 34, 4, 4).bodies.item(0); block.name = 'Block'
        rod(32, 2, 1, 4, CUT)
        const s = sketch(XZ), at = s.modelToSketchSpace(point(32, 0, 2)); s.sketchCurves.sketchCircles.addByCenterRadius(at, 0.6)
        const cross = root.features.extrudeFeatures.createInput(prof(s), CUT); cross.setSymmetricExtent(value('20 cm'), true); cross.participantBodies = [block]
        root.features.extrudeFeatures.add(cross)
        fillet(block.edges.toArray().filter(along('z')).slice(0, 2), 0.5)
        design.exportManager.execute(design.exportManager.createSTEPExportOptions('parts/P-1_All of it.step', root))";
    here.run(&here.open("Motor"), script);
    let host = here.open("frame");
    // With materials, which are not in the file.
    let script = "const part = bring('parts/P-1_All of it.step').component, listed = app.materialLibraries.itemByName('Mahito').materials
        part.material = listed.itemByName('PLA'); part.bRepBodies.item(1).material = listed.itemByName('Copper')";
    here.run(&host, script);
    let model = host.model();
    let outline = model.whole_outline().unwrap();
    let mut report = there_and_back(&here, &outline, "");
    assert_eq!(report["ok"], true, "{:#}", report["error"]);
    let result = report["result"].take();
    assert_eq!(result["pushed"], json!({ "features": 2, "notes": [] }));
    assert_eq!(result["log"], json!(["start", "body", "body", "body", "body", "finish Tip,Dish,Ring,Block"]));
    let pulled = &result["pulled"];
    assert_eq!((&pulled["notes"], &pulled["beyond"]), (&json!([]), &json!([])));
    let (part, base) = (&pulled["outline"]["components"][1], &pulled["outline"]["timeline"][1]);
    assert_eq!((&part["part_number"], &part["description"]), (&json!("P-1"), &json!("All of it")));
    assert_eq!(pulled["outline"]["components"][0]["part_number"], "", "the time it was made is no number");
    assert_eq!((&base["type"], &base["file"]), (&json!("import"), &json!("parts/P-1_All of it.step")));
    let (back, notes) = Model::from_outline_in(&pulled["outline"], here.files()).unwrap();
    let measured = |model: &Model| {
        let of =
            |b: &Arc<Body>| (model.doc.bodies[&b.id].clone(), b.brep().volume, b.brep().area, b.brep().edges.len());
        model.bodies().iter().map(of).collect::<Vec<_>>()
    };
    assert_eq!((measured(&back), notes.len()), (measured(&model), 0));
    let made_of = |model: &Model| {
        let given = model.doc.components.iter().map(|c| model.doc.material_in(&c.id).to_owned());
        given.chain(model.bodies().iter().map(|b| model.doc.material_of(&b.id).to_owned())).collect::<Vec<_>>()
    };
    assert_eq!(made_of(&model), ["Steel", "PLA", "PLA", "Copper", "PLA", "PLA"]);
    assert_eq!(made_of(&back), made_of(&model));

    // Brought in there, it has no file. It is told by its faces, and those make one.
    let unmarked = "design.timeline.item(1).entity.attributes = { itemByName: () => null }";
    let mut told = there_and_back(&here, &outline, unmarked);
    let base = told["result"]["pulled"]["outline"]["timeline"][1].take();
    assert!(base.get("file").is_none(), "{base}");
    let part = &model.doc.components[1];
    let text = written(&base["bodies"], part).unwrap();
    assert_eq!(text, written(&base["bodies"], part).unwrap());
    std::fs::write(here.0.join("parts/again.step"), &text).unwrap();
    let second = here.open("frame");
    let about = here
        .run(&second, "const c = bring('parts/again.step').component; return [c.name, c.partNumber, c.description]");
    assert_eq!(about, json!(["Motor", "P-1", "All of it"]));
    for (one, other) in measured(&second.model()).iter().zip(measured(&model)) {
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9 * b;
        assert!(near(one.1, other.1) && near(one.2, other.2), "{one:?} {other:?}");
        assert_eq!((&one.0, one.3), (&other.0, other.3));
    }

    // Changed there, it is not the file's any more.
    let less = "const part = design.allComponents.item(1).bRepBodies.toArray()[0]; Object.defineProperty(part, 'area', { value: 1 })";
    let changed = there_and_back(&here, &outline, less);
    let error = Model::from_outline_in(&changed["result"]["pulled"]["outline"], here.files()).unwrap_err();
    assert_eq!(error.code, "NEEDS_FUSION");
    assert!(error.message.contains("what is in it is not what is in parts/P-1_All of it.step any more"), "{error}");

    // What Fusion makes otherwise is not kept.
    let mut wrong = outline.clone();
    wrong["timeline"][1]["bodies"][3]["counts"]["edges"] = json!(7);
    let refused = there_and_back(&here, &wrong, "");
    let message = refused["error"]["message"].as_str().unwrap();
    assert!(message.contains("Block of parts/P-1_All of it.step cannot be built from its faces: it has"), "{message}");
}

/// Where Fusion lays a sketch on each face of a part that it imported itself: along the planes of the file, and
/// not as on a face that `push` made. These are the middle of the face, x, y and the origin, as measured there.
#[allow(clippy::approx_constant)] // as they were written down
const THEIRS: [[[f64; 3]; 4]; 13] = [
    [[0.7291, 2.6177, 0.9498], [0.2455, 0.0818, 0.9659], [-0.3162, 0.9487, 0.0], [1.1196, 0.3732, -0.3162]],
    [[1.6647, 5.2984, 0.9667], [0.183, -0.183, 0.9659], [0.7071, 0.7071, 0.0], [-1.866, 1.866, 0.7071]],
    [[10.0, 1.5, 1.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0], [10.0, 0.0, 0.0]],
    [[11.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, 0.0]],
    [[11.0, 1.5, 0.0], [1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 0.0]],
    [[11.0, 1.5, 2.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 2.0]],
    [[11.0, 3.0, 1.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 3.0, 0.0]],
    [[12.0, 1.5, 1.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [12.0, 0.0, 0.0]],
    [[2.963, 3.837, 0.0], [1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 0.0]],
    [[2.9703, 3.839, 2.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 2.0]],
    [[2.9846, 1.7626, 0.9647], [0.9722, 0.2258, -0.0624], [0.0, 0.2662, 0.9639], [-0.1646, 0.6586, -0.1819]],
    [[4.3639, 5.783, 0.9555], [-0.1436, -0.2154, 0.9659], [0.8321, -0.5547, 0.0], [3.8756, 5.8134, 1.8721]],
    [[5.2477, 3.555, 0.9583], [-0.2455, 0.0818, 0.9659], [-0.3162, -0.9487, 0.0], [3.6387, -1.2129, 1.0277]],
];

/// A sketch on a face of a part that Fusion imported itself keeps the axes it has there. A push makes the face
/// anew, where a new sketch has others, and what is drawn stays where it is.
#[test]
fn a_sketch_on_a_part_that_fusion_imported_keeps_its_axes() {
    let here = Folder::new("axes");
    here.run(
        &here.open("part"),
        "const X = root.features.extrudeFeatures
         const block = (points, taper) => {
           const s = sketch(), P = points.map(([x, y]) => point(x, y, 0)), first = line(s, P[0], P[1]); let last = first
           for (const p of P.slice(2)) last = line(s, last.endSketchPoint, p)
           line(s, last.endSketchPoint, first.startSketchPoint)
           const i = X.createInput(prof(s), NEW)
           i.setOneSideExtent(F.DistanceExtentDefinition.create(value('20 mm')), F.ExtentDirections.PositiveExtentDirection, value(taper)); X.add(i)
         }
         block([[1, 1], [5, 2], [6, 5], [3, 7], [0, 4]], '-15 deg'); block([[10, 0], [12, 0], [12, 3], [10, 3]], '0 deg')
         design.exportManager.execute(design.exportManager.createSTEPExportOptions('parts/part.step', root))",
    );
    // A sketch on every face, and then as Fusion would have told of it.
    let host = here.open("frame");
    here.run(
        &host,
        "const c = bring('parts/part.step').component
         for (const f of c.bRepBodies.toArray().flatMap((b) => b.faces.toArray())) {
           const { x, y, z } = f.centroid; c.sketches.addWithoutEdges(f).name = [x, y, z].map((v) => v.toFixed(3)).join(' ')
         }",
    );
    let near = |a: V3, b: [f64; 3]| a.dist(b.into()) < 2e-4;
    let read = |json: &Json| serde_json::from_value::<Axes>(json["frame"].clone()).unwrap().frame();
    let mut outline = host.model().outline();
    let mut theirs = Vec::new();
    for told in outline["timeline"].as_array_mut().unwrap().iter_mut().filter(|f| f["type"] == "sketch") {
        let name = told["name"].as_str().unwrap();
        let at: Vec<f64> = name.split(' ').map(|n| n.parse().unwrap()).collect();
        let [_, x, y, o] =
            THEIRS.into_iter().find(|t| V3::from(t[0]).dist(v3(at[0], at[1], at[2])) < 2e-3).expect(name);
        // They are rounded, but every y is square to an axis, which makes it exact.
        let ours = read(told);
        let square = [V3::X, V3::Y, V3::Z].into_iter().find(|a| a.dot(y.into()) == 0.0 && a.cross(ours.z).len() > 0.1);
        let level = square.expect(name).cross(ours.z).unit();
        let there = if level.dot(y.into()) < 0.0 { -level } else { level };
        let there = Frame { o: ours.o, x: there.cross(ours.z), y: there, z: ours.z };
        assert!(near(there.o, o) && near(there.x, x) && near(there.y, y), "{name}: {there:?}");
        told["frame"] = json!(Axes::of(&there));
        theirs.push(there);
    }
    assert_eq!(theirs.len(), 13);
    let laid = |model: &Model| {
        let outline = model.outline();
        let sketches = outline["timeline"].as_array().unwrap().iter().filter(|f| f["type"] == "sketch");
        sketches.map(read).collect::<Vec<_>>()
    };
    let same = |model: &Model| {
        assert!(model.first_issue().is_none(), "{:?}", model.first_issue());
        for (one, other) in laid(model).iter().zip(&theirs) {
            let off = one.o.dist(other.o) + one.x.dist(other.x) + one.y.dist(other.y);
            assert!(off < 1e-9, "{one:?} {other:?}");
        }
    };
    let (model, notes) = Model::from_outline_in(&outline, here.files()).unwrap();
    assert_eq!(notes, [""; 0]);
    same(&model);

    // Drawn on in those axes, and written and read.
    let there = Arc::new(Headless::new(model, false));
    here.run(
        &there,
        "const c = root.occurrences.item(0).component, X = c.features.extrudeFeatures
         for (const s of c.sketches.toArray()) {
           const p = s.modelToSketchSpace(s.referencePlane.centroid), L = rect(s, p.x - 0.3, p.y - 0.1, p.x + 0.3, p.y + 0.1)
           s.geometricConstraints.addHorizontal(L.item(0))
           s.sketchDimensions.addDistanceDimension(L.item(0).startSketchPoint, L.item(0).endSketchPoint, F.DimensionOrientations.HorizontalDimensionOrientation, p)
         }
         for (const s of c.sketches.toArray()) X.addSimple(prof(s), value(0.1), NEW)",
    );
    let model = there.model();
    let text = model.doc.to_json();
    same(&model);
    same(&Model::in_folder(Document::from_json(&text).unwrap(), here.files()).unwrap());

    // Pulled from a design in which the sketches lie so.
    let source = |name, changed: &[(&str, &str)]| {
        let source = changed.iter().fold(builtins::find(name).unwrap().source.to_owned(), |source, (was, now)| {
            assert!(source.contains(was), "{name} has no {was}");
            source.replace(was, now)
        });
        format!("return ({source}\n)")
    };
    // Mahito tells no shells to a script, so here the file is named by hand.
    let no_shells = [("f.sourceBodies", "f.bodies"), ("boundary(b)", "{}")];
    let mut pulled = here.run(&there, &format!("{}()", source("pull", &no_shells)));
    assert_eq!((&pulled["notes"], &pulled["beyond"]), (&json!([]), &json!([])));
    for key in ["file", "sum"] {
        pulled["outline"]["timeline"][1][key] = model.outline()["timeline"][1][key].clone();
    }
    let (back, notes) = Model::from_outline_in(&pulled["outline"], here.files()).unwrap();
    assert_eq!(notes, [""; 0]);
    same(&back);
    let solids = |model: &Model| model.bodies().iter().map(|b| (b.brep().volume, b.brep().centre)).collect::<Vec<_>>();
    let alike = |one: &Model, other: &Model| {
        assert_eq!((one.bodies().len(), other.bodies().len()), (15, 15));
        for ((v, c), (w, d)) in solids(one).into_iter().zip(solids(other)) {
            assert!((v - w).abs() < 1e-9 && c.dist(d) < 1e-9, "{v} {c:?}, {w} {d:?}");
        }
    };
    alike(&back, &model);

    // Pushed to where the part is already, as `push` makes that of things only Fusion has.
    let mut outline = back.outline();
    outline["timeline"].as_array_mut().unwrap().drain(..2);
    let with_part = r#"["root", root], ["c1", bring("parts/part.step").component]"#;
    let push = source("push", &[(r#"["root", root]"#, with_part)]);
    let fusion = here.open("frame");
    let pushed = here.run(&fusion, &format!("{push}({{ outline: {outline} }})"));
    let now = fusion.model();
    alike(&now, &model);
    // On four of the slanting faces a level line is neither level nor upright there. On the fifth it is upright.
    let slant = "2 horizontal or vertical constraints and dimensions were left out";
    let notes: Vec<&str> = pushed["notes"].as_array().unwrap().iter().filter_map(Json::as_str).collect();
    assert!(notes.len() == 4 && notes.iter().all(|n| n.contains(slant)), "{notes:?}");
    // Only on the two tops a new sketch lies the same way. It comes back with the axes that it has there now.
    let same_way = |one: &Model, other: &Model| {
        laid(one).iter().zip(laid(other)).filter(|(a, b)| a.x.dist(b.x) < 1e-9 && a.y.dist(b.y) < 1e-9).count()
    };
    assert_eq!(same_way(&now, &back), 2);
    let (again, _) = Model::from_outline_in(&now.outline(), here.files()).unwrap();
    assert_eq!(same_way(&again, &now), 13);
    alike(&again, &now);
}

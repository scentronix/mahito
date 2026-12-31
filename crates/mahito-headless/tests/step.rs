//! STEP files in a document: imported, built on, gone and changed.

use std::path::PathBuf;
use std::sync::Arc;

use mahito_headless::{Headless, Project};
use mahito_model::units::Units;
use mahito_model::{Document, Files, Model};
use mahito_script::{Host, Job, Options, execute};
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

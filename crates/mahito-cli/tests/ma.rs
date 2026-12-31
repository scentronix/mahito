//! `ma` as it is used: the program itself, on documents in a folder of its own, without Fusion.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use mahito_headless::{Headless, Project};
use mahito_link::Server;
use mahito_model::units::Units;
use mahito_model::{Document, Files, Model};
use mahito_script::{Host, Job, Options, builtins, execute};
use serde_json::{Value as Json, json};

struct Folder(PathBuf);

impl Folder {
    fn new() -> Folder {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!("ma-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&path).unwrap();
        Folder(mahito_script::policy::canonical(&path).unwrap())
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ma"));
        command.current_dir(&self.0).env("MAHITO_HOME", self.0.join("home")).stdin(Stdio::null());
        for name in ["MAHITO_DOCUMENT", "MAHITO_SESSION", "MAHITO_HOST"] {
            command.env_remove(name);
        }
        command
    }

    /// Runs `ma` and returns its whole answer.
    fn ask(&self, args: &[&str]) -> Json {
        let out = self.command().args(args).arg("--json").output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}: {text} {}", String::from_utf8_lossy(&out.stderr)))
    }

    fn ma(&self, args: &[&str]) -> Json {
        let mut answer = self.ask(args);
        assert_eq!(answer["ok"], true, "{args:?}: {:#}", answer["error"]);
        answer["result"].take()
    }

    fn fails(&self, args: &[&str]) -> Json {
        let mut answer = self.ask(args);
        assert_eq!(answer["ok"], false, "{args:?} should fail: {answer:#}");
        answer["error"].take()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const BOX: &str = "const s = root.sketches.add(root.xYConstructionPlane)
s.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(ma.params.width ?? 4, 2, 0))
const body = root.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), 0).bodies.item(0)
return Math.round(body.volume * 1e6) / 1e6";

/// `0` is the join operation, which makes a body when there is none to join.
fn make_box(folder: &Folder) -> Json {
    folder.ma(&["run", "-e", BOX])
}

#[test]
fn a_document_is_made_changed_and_taken_back() {
    let here = Folder::new();
    assert_eq!(here.fails(&["inspect"])["code"], "NO_DOCUMENT");
    assert_eq!(here.ma(&["new", "plate"])["document"], "plate.mahito");
    assert_eq!(here.fails(&["new", "plate"])["code"], "BAD_PARAMS");

    let made = make_box(&here);
    assert_eq!((&made["result"], &made["changed"]["bodies"], &made["step"]), (&json!(8), &json!("+1"), &json!(2)));
    assert_eq!(here.ma(&["inspect", "bodies"])["bodies"]["count"], 1);
    assert!((here.ma(&["measure"])["bodies"][0]["volume"].as_f64().unwrap() - 8.0).abs() < 1e-9);

    // Reading changes nothing, and neither does a probe or a script that fails.
    assert!(here.ma(&["run", "-e", "return root.name"]).get("step").is_none());
    let probed = here.ma(&["run", "--probe", "-e", BOX, "--param", "width=6"]);
    assert_eq!((&probed["result"], &probed["would_change"]["timeline"]), (&json!(12), &json!("+2")));
    let failed = here.fails(&["run", "-e", &format!("{}\nthrow new Error('no')", BOX.replace("return ", ""))]);
    assert_eq!((&failed["message"], &failed["details"]["line"]), (&json!("no"), &json!(5)));
    assert_eq!(here.ma(&["history"])["steps"].as_array().unwrap().len(), 2);

    let undone = here.ma(&["undo"]);
    assert_eq!((&undone["steps"], &undone["changed"]["bodies"]), (&json!(1), &json!("-1")));
    assert_eq!(here.ma(&["undo", "--steps", "5"])["steps"], 0);
    assert_eq!(here.ma(&["redo"])["changed"]["bodies"], "+1");
    let thicker = "root.features.extrudeFeatures.item(0).extentOne.distance.expression = '30 mm'";
    assert_eq!(here.ma(&["run", "-e", thicker])["changed"], json!({ "set": { "d1": "10 mm -> 30 mm" } }));

    // A file somebody broke is reported, and is one step back from whole.
    std::fs::write(here.0.join("plate.mahito"), "{}").unwrap();
    assert_eq!(here.fails(&["inspect"])["code"], "BAD_DOCUMENT");
    here.ma(&["history"]); // which notices it
    std::fs::write(here.0.join("plate.mahito"), "[]").unwrap();
    let undone = here.ma(&["undo"]);
    assert_eq!((&undone["steps"], &undone["issues"][0]["state"]), (&json!(1), &json!("error")), "still broken");
    assert_eq!(here.ma(&["undo"])["issues"], json!([]));
    assert_eq!(here.ma(&["inspect", "bodies"])["bodies"]["count"], 1);

    here.ma(&["new", "parts/lid", "--units", "in"]);
    here.ma(&["new", "lid"]);
    assert_eq!(here.fails(&["inspect"])["code"], "NO_DOCUMENT", "there are two now");
    let units = here.ma(&["inspect", "-d", "parts/lid"])["summary"]["display_units"].take();
    assert_eq!(units, "in");
    let status = here.ma(&["status"]);
    assert_eq!(
        (&status["documents"], &status["fusion"]["running"]),
        (&json!(["lid.mahito", "plate.mahito"]), &json!(false))
    );
}

/// What is kept of a design may never be seen in an answer: each has to be the same as in a folder where
/// nothing is kept.
#[test]
fn a_kept_design_changes_no_answer() {
    let here = Folder::new();
    here.ma(&["new", "plate"]);
    let (file, kept) = (here.0.join("plate.mahito"), here.0.join("home/worked-out"));
    let files = || -> Vec<PathBuf> { std::fs::read_dir(&kept).unwrap().map(|e| e.unwrap().path()).collect() };
    let check = |what: &str| {
        let there = Folder::new();
        std::fs::copy(&file, there.0.join("plate.mahito")).unwrap();
        for args in [&["measure"][..], &["inspect", "bodies,timeline,parameters,issues"]] {
            let wanted = there.ma(args);
            assert_eq!(here.ma(args), wanted, "{what}");
            assert_eq!(here.ma(args), wanted, "{what}, once more");
        }
    };
    make_box(&here);
    check("made");
    let hole = "const s = root.sketches.add(root.xYConstructionPlane)
        s.sketchCurves.sketchCircles.addByCenterRadius(point(1, 1, 0), 0.4)
        root.features.extrudeFeatures.addSimple(s.profiles.item(0), value('10 mm'), 1)";
    here.ma(&["run", "-e", hole]);
    check("with a hole");
    here.ma(&["run", "-e", "design.allParameters.item(0).expression = '15 mm'"]);
    check("changed");
    here.ma(&["undo"]);
    check("undone");
    here.ma(&["redo"]);
    check("done again");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replace("15 mm", "17 mm")).unwrap();
    check("edited by hand");

    // Its edge is looked for among the bodies there were before it, which are not in the file.
    let chamfer = "const i = root.features.chamferFeatures.createInput2(), all = adsk.core.ObjectCollection.create()
        all.add(root.bRepBodies.item(0).edges.item(0))
        i.chamferEdgeSets.addEqualDistanceChamferEdgeSet(all, value('1 mm'), false)
        root.features.chamferFeatures.add(i)";
    here.ma(&["run", "-e", chamfer]);
    here.ma(&["run", "-e", "design.allParameters.item(0).expression = '16 mm'"]);
    for args in [&["diff"][..], &["diff", "1"], &["interference"]] {
        let told = here.ma(args);
        assert_eq!(here.ma(args), told, "{args:?}");
        std::fs::remove_dir_all(&kept).unwrap();
        assert_eq!(here.ma(args), told, "{args:?} with nothing kept");
    }

    for bytes in [&b""[..], b"mahito", &[0xff; 5000]] {
        files().iter().for_each(|path| std::fs::write(path, bytes).unwrap());
        check("damaged");
    }
    std::fs::remove_dir_all(&kept).unwrap();
    std::fs::write(&kept, "in the way").unwrap();
    check("nowhere to keep it");
    std::fs::remove_file(&kept).unwrap();

    // Several at once, which all write the same file.
    let asked: Vec<_> =
        (0..6).map(|_| here.command().args(["measure", "--json"]).stdout(Stdio::piped()).spawn().unwrap()).collect();
    let answers: Vec<_> = asked.into_iter().map(|child| child.wait_with_output().unwrap().stdout).collect();
    assert!(answers.iter().all(|answer| *answer == answers[0]) && !answers[0].is_empty());
    assert_eq!(files().len(), 1, "nothing half written is left");
}

/// Reading an older document can change it: copies that touch were one body, and what names that has lost it.
/// Its file stays as it is until something is changed, and what is kept for it says the same every time.
#[test]
fn a_kept_older_design_changes_no_answer() {
    let row = "const all = root.features, F = adsk.fusion
        const box = (x0, x1, y1, op) => { const s = root.sketches.add(root.xYConstructionPlane)
          s.sketchCurves.sketchLines.addTwoPointRectangle(point(x0, 0, 0), point(x1, y1, 0))
          const input = all.extrudeFeatures.createInput(s.profiles.item(0), op); input.setDistanceExtent(false, value(1)); return input }
        const block = all.extrudeFeatures.add(box(0, 2, 2, 3)), rows = all.rectangularPatternFeatures
        const row = rows.add(rows.createInput(adsk.core.ObjectCollection.createWithArray([block]), root.xConstructionAxis, value(3), value(2), F.PatternDistanceType.SpacingPatternDistanceType))
        const cut = box(0, 6, 0.5, 1); cut.participantBodies = [root.bRepBodies.item(1)]; all.extrudeFeatures.add(cut)";
    for suppressed in [false, true] {
        let (here, bare) = (Folder::new(), Folder::new());
        here.ma(&["new", "row"]);
        here.ma(&["run", "-e", row]);
        let file = |folder: &Folder| folder.0.join("row.mahito");
        let mut doc: Json = serde_json::from_str(&std::fs::read_to_string(file(&here)).unwrap()).unwrap();
        assert_eq!(doc.as_object_mut().unwrap().remove("touching"), Some(json!(["f3"])));
        doc["mahito"] = json!(1);
        doc["timeline"][2]["suppressed"] = json!(suppressed);
        let older = format!("{doc:#}\n");
        std::fs::remove_dir_all(here.0.join(".mahito")).unwrap();
        [&here, &bare].iter().for_each(|folder| std::fs::write(file(folder), &older).unwrap());

        let same = |args: &[&str]| {
            let out =
                bare.command().env("MAHITO_HOME", "").env_remove("HOME").args(args).arg("--json").output().unwrap();
            let mut wanted: Json = serde_json::from_slice(&out.stdout).unwrap();
            let mut told = here.ask(args);
            // How long it took is in there as well.
            [&mut wanted, &mut told].into_iter().for_each(|answer| drop(answer["result"]["stats"].take()));
            assert_eq!(told, wanted, "{args:?}");
            let text = std::fs::read_to_string(file(&here)).unwrap();
            assert_eq!(text, std::fs::read_to_string(file(&bare)).unwrap(), "{args:?}");
            (told["result"]["issues"].to_string(), text)
        };
        let looks = || {
            for args in
                [&["inspect", "bodies,timeline,parameters,issues"][..], &["measure"], &["run", "-e", "return 1"]]
            {
                assert_eq!(same(args), same(args), "{args:?}");
            }
            same(&["inspect", "issues"])
        };
        let (issues, text) = looks();
        assert_eq!(text, older, "looking at it does not write it");
        assert!(suppressed || issues.contains("was several copies that touch each other"), "{issues}");
        same(&["run", "-e", "design.allParameters.item(0).expression = '12 mm'"]);
        let changed = looks();
        same(&["undo"]);
        assert_eq!(looks(), (issues, text));
        same(&["redo"]);
        assert_eq!(looks(), changed);
        same(&["run", "-e", "root.features.rectangularPatternFeatures.item(0).isSuppressed = false"]);
        let (issues, _) = looks();
        assert!(issues.contains("was several copies that touch each other"), "{issues}");
        assert!(here.0.join("home/worked-out").exists() && !bare.0.join("home").exists());
    }
}

/// The same for parts, with a joint that only warns and pins that count from the middle on.
#[test]
fn kept_joints_change_no_answer() {
    let here = Folder::new();
    here.ma(&["new", "parts"]);
    let parts = "const F = adsk.fusion, shift = (x, y) => { const m = adsk.core.Matrix3D.create(); m.translation = vector(x, y, 0); return m }
        const part = (x, y) => { const o = root.occurrences.addNewComponent(shift(x, y)), own = o.component, s = own.sketches.add(own.xYConstructionPlane)
          s.sketchCurves.sketchCircles.addByCenterRadius(point(0, 0, 0), 1); own.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), 3); return o }
        const rim = (o, i) => F.JointGeometry.createByCurve(o.bRepBodies.item(0).edges.toArray().sort((p, q) => p.boundingBox.minPoint.z - q.boundingBox.minPoint.z)[i], F.JointKeyPointTypes.CenterKeyPoint)
        const join = (one, two) => { const i = root.joints.createInput(rim(one, 0), rim(two, 1)); i.setAsRevoluteJointMotion(2); return root.joints.add(i) }
        const [a, b, c, d] = [part(0, 0), part(5, 0), part(9, 0), part(20, 0)]
        b.isGrounded = true; join(a, b); b.isGrounded = false; join(c, b).jointMotion.rotationValue = 1; c.isGrounded = true
        b.isGroundToParent = true; join(d, c); root.occurrences.addExistingComponent(d.component, shift(0, 0))";
    here.ma(&["run", "-e", parts]);
    let (kept, all) = (here.0.join("home/worked-out"), "const all = design.allParameters.toArray();");
    let state =
        "return [root.occurrences.toArray().map((o) => [o.transform2.asArray(), o.isGrounded, o.isGroundToParent]),
        root.joints.toArray().map((j) => [j.healthState, j.errorOrWarningMessage])]";
    let answers = || {
        let parts = here.ma(&["run", "--probe", "-e", state])["result"].take();
        [parts, here.ma(&["measure"]), here.ma(&["inspect", "timeline,issues"])]
    };
    let mut warned = Vec::new();
    for change in [
        "",
        &format!("{all} all[0].expression = '22 mm'"),
        "root.joints.item(1).offset.expression = '3 mm'",
        "root.joints.item(1).deleteMe()",
        "root.occurrences.item(2).isGrounded = false",
    ] {
        here.ma(&["run", "-e", change]);
        let warm = answers();
        std::fs::remove_dir_all(&kept).unwrap();
        assert_eq!(answers(), warm, "{change}");
        assert_eq!(answers(), warm, "{change}, and once more");
        warned.push(warm[0][1][0][0].clone());
        if change.contains("deleteMe") {
            let told = here.ma(&["diff"])["features"].take();
            assert_eq!(told["changed"], json!(null), "a pin after it is after another now: {told:#}");
        }
    }
    assert_eq!(warned, [1; 5], "the first joint warns all the time");
}

/// What a pin is about is the joints after it, and not which feature happens to be before it.
#[test]
fn a_diff_says_which_parts_are_pinned_for_other_joints() {
    let parts = "const F = adsk.fusion, shift = (x) => { const m = adsk.core.Matrix3D.create(); m.translation = vector(x, 0, 0); return m }
        const part = (x) => { const o = root.occurrences.addNewComponent(shift(x)), own = o.component, s = own.sketches.add(own.xYConstructionPlane)
          s.sketchCurves.sketchCircles.addByCenterRadius(point(0, 0, 0), 1); own.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), 3); return o }
        const rim = (o, i) => F.JointGeometry.createByCurve(o.bRepBodies.item(0).edges.toArray().sort((p, q) => p.boundingBox.minPoint.z - q.boundingBox.minPoint.z)[i], F.JointKeyPointTypes.CenterKeyPoint)
        const join = (one, two) => { const i = root.joints.createInput(rim(one, 0), rim(two, 1)); i.setAsRigidJointMotion(); return root.joints.add(i) }
        const other = (name) => { root.sketches.add(root.xYConstructionPlane).name = name }";
    let changed = |make: &str, change: &str| {
        let here = Folder::new();
        here.ma(&["new", "parts"]);
        here.ma(&["run", "-e", &format!("{parts}\n{make}")]);
        here.ma(&["run", "-e", change]);
        here.ma(&["diff"])["features"]["changed"].take()
    };
    let past = changed(
        "const [, b, a] = [part(-9), part(0), part(6)]; other('before'); a.isGrounded = true; join(b, a)",
        "const a = root.occurrences.item(2); root.joints.item(0).timelineObject.rollTo(true); a.isGrounded = false
         design.timeline.moveToEnd(); a.isGrounded = true",
    );
    assert_eq!(past, json!([{ "name": "Component3:1", "type": "Component", "changed": ["pins"] }]), "{past:#}");
    let gone = changed(
        "const a = [part(0), part(6)][1]; a.isGrounded = true; other('one'); other('gone'); a.isGrounded = false; other('two'); a.isGrounded = true",
        "root.sketches.itemByName('gone').deleteMe()",
    );
    assert_eq!(gone, json!(null), "{gone:#}");
}

/// A project can come from somebody else, and what is in it may not go for a design that was worked out.
#[cfg(unix)]
#[test]
fn a_project_cannot_bring_a_kept_design() {
    use std::os::unix::fs::{MetadataExt, symlink};
    let (here, there) = (Folder::new(), Folder::new());
    here.ma(&["new", "plate"]);
    make_box(&here);
    let measured = here.ma(&["measure"]);
    // The very file `ma` would look for, but of another design, in a folder that is somewhere else.
    let text = std::fs::read_to_string(here.0.join("plate.mahito")).unwrap();
    let home = here.0.join("home/worked-out");
    for entry in std::fs::read_dir(&home).unwrap() {
        std::fs::write(there.0.join(entry.unwrap().file_name()), &text).unwrap();
    }
    for i in 0..300 {
        std::fs::write(there.0.join(format!("{i:016x}")), "mine").unwrap();
    }
    symlink(&there.0, here.0.join(".mahito/worked-out")).unwrap();
    let all = || {
        let mut files: Vec<_> = std::fs::read_dir(&there.0)
            .unwrap()
            .map(|entry| (entry.as_ref().unwrap().path(), entry.unwrap().metadata().unwrap()))
            .map(|(path, about)| (std::fs::read(&path).unwrap(), path, about.modified().unwrap()))
            .collect();
        files.sort();
        files
    };
    let before = all();
    assert_eq!(here.ma(&["measure"]), measured);
    std::fs::remove_dir_all(&home).unwrap();
    assert_eq!(here.ma(&["measure"]), measured, "worked out again");
    here.ma(&["run", "-e", "design.allParameters.item(0).expression = '15 mm'"]);
    assert!(all() == before, "nothing outside the project is touched");

    // Nor can anybody else on the machine look at what is kept.
    let mode = |path: &Path| path.metadata().unwrap().mode() & 0o777;
    assert_eq!(mode(&home), 0o700);
    assert!(std::fs::read_dir(&home).unwrap().all(|entry| mode(&entry.unwrap().path()) == 0o600));

    // Without a home folder it would be in the project.
    std::fs::remove_file(here.0.join(".mahito/worked-out")).unwrap();
    for home in ["", ".mahito"] {
        let mut command = here.command();
        command.env_remove("HOME").env_remove("USERPROFILE").env("MAHITO_HOME", home);
        assert!(command.arg("measure").output().unwrap().status.success());
        assert!(!here.0.join(".mahito/worked-out").exists());
    }
}

/// A copy is the same text, and need not be worked out again.
#[test]
fn a_kept_design_is_found_from_every_project() {
    let (here, there) = (Folder::new(), Folder::new());
    here.ma(&["new", "plate"]);
    make_box(&here);
    std::fs::copy(here.0.join("plate.mahito"), there.0.join("copy.mahito")).unwrap();
    let files = || std::fs::read_dir(here.0.join("home/worked-out")).unwrap().count();
    let before = files();
    let measured =
        there.command().env("MAHITO_HOME", here.0.join("home")).args(["measure", "--json"]).output().unwrap();
    let measured: Json = serde_json::from_slice(&measured.stdout).unwrap();
    assert_eq!(measured["result"]["bodies"], here.ma(&["measure"])["bodies"]);
    assert_eq!(files(), before);
}

#[cfg(unix)]
#[test]
fn a_disk_that_cannot_be_written_is_no_error() {
    use std::os::unix::fs::PermissionsExt;
    let (here, there) = (Folder::new(), Folder::new());
    here.ma(&["new", "plate"]);
    make_box(&here);
    std::fs::copy(here.0.join("plate.mahito"), there.0.join("plate.mahito")).unwrap();
    let allow = |mode| std::fs::set_permissions(&there.0, std::fs::Permissions::from_mode(mode)).unwrap();
    allow(0o555);
    let answer = there.ask(&["measure"]);
    allow(0o755);
    assert_eq!(answer["result"], here.ma(&["measure"]));
}

#[test]
fn one_thing_is_shown_alone() {
    let here = Folder::new();
    here.ma(&["new", "part"]);
    // Two parts, one of them used twice, and each with a body of the same name.
    let script = "const at = (x) => { const m = adsk.core.Matrix3D.create(); m.translation = adsk.core.Vector3D.create(x, 0, 0); return m }
        const make = (name, x, size) => { const o = root.occurrences.addNewComponent(at(x)), c = o.component; c.name = name
          const s = c.sketches.add(c.xYConstructionPlane)
          s.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(size, 2, 0))
          c.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), 3); return o }
        make('base', 0, 4)
        const lid = make('lid', 9, 1); root.occurrences.addExistingComponent(lid.component, at(20))";
    here.ma(&["run", "-e", script]);
    let picture = |more: &[&str]| {
        let out = here.ma(&[&["preview", "--width", "200", "--height", "150"], more].concat());
        std::fs::read(out["path"].as_str().unwrap()).unwrap()
    };
    let (all, base, lid) = (picture(&[]), picture(&["--component", "base"]), picture(&["--component", "lid"]));
    assert!(all != base && base != lid && all != lid);
    assert!(picture(&["--component", "lid", "--body", "Body1"]) == lid);
    assert!(picture(&["--component", "part"]) == all);
    assert!(here.0.join(".mahito/previews/part-lid-body-Body1-iso.png").is_file());
    for (wrong, hint) in [
        (&["--component", "nose"][..], "There are: part, base, lid."),
        (&["--component", "lid", "--body", "nose"], "There are: Body1."),
        (&["--body", "Body1"], "Name one of these as the component: base, lid."),
    ] {
        let error = here.fails(&[&["preview"], wrong].concat());
        assert_eq!((&error["code"], &error["hint"]), (&json!("BAD_PARAMS"), &json!(hint)), "{wrong:?}");
    }

    // Names are numbered now, but a document from before can have the same one twice.
    let twice = |numbered: &str, name: &str| {
        let file = here.0.join("part.mahito");
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains(numbered), "{text}");
        std::fs::write(file, text.replace(numbered, name)).unwrap();
    };

    // All bodies of one name in a component are shown, not only the first.
    let more = "const c = root.occurrences.item(1).component, s = c.sketches.add(c.xYConstructionPlane)
        s.sketchCurves.sketchLines.addTwoPointRectangle(point(3, 0, 0), point(5, 2, 0))
        const b = c.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), 3).bodies.item(0); b.name = 'Body1'";
    here.ma(&["run", "-e", more]);
    twice("Body1 (1)", "Body1");
    let both = picture(&["--component", "lid", "--body", "Body1"]);
    assert!(both != lid && both == picture(&["--component", "lid"]));

    // Components of one name cannot be told apart by it.
    here.ma(&["run", "-e", "root.occurrences.item(0).component.name = 'lid'"]);
    twice("lid (1)", "lid");
    let error = here.fails(&["preview", "--component", "lid"]);
    assert_eq!(error["message"], "There are 2 components named 'lid': lid:1, lid:1.");
    assert!(error["hint"].as_str().unwrap().contains("give one another name first"), "{error}");
    let error = here.fails(&["preview", "--body", "Body1"]);
    assert_eq!(error["message"], "There is a body named 'Body1' in each of: lid, lid.");
    assert!(error["hint"].as_str().unwrap().starts_with("Nothing else tells"), "{error}");

    here.ma(&["new", "none"]);
    assert_eq!(here.fails(&["preview", "-d", "none", "--body", "nose"])["hint"], "There are none.");
    let error = here.fails(&["preview", "-d", "none", "--setup", "top"]);
    assert_eq!(error["code"], "NEEDS_FUSION");
    assert!(error["hint"].as_str().unwrap().contains("`ma fusion preview`"), "{error}");
}

#[test]
fn files_are_written_inside_the_project() {
    let here = Folder::new();
    here.ma(&["new", "part"]);
    make_box(&here);
    let starts = |path: &str, with: &[u8]| {
        assert!(std::fs::read(here.0.join(path)).unwrap().starts_with(with), "{path}");
    };
    assert_eq!(here.ma(&["export", "out/part.stp"])["format"], "step");
    starts("out/part.stp", b"ISO-10303-21");
    here.ma(&["export", "part", "--format", "3mf"]);
    starts("part.3mf", b"PK");
    here.ma(&["export", "part.stl"]);
    here.ma(&["preview", "--view", "top", "--width", "64", "--height", "48"]);
    starts(".mahito/previews/part-top.png", b"\x89PNG");
    let picture = here.ma(&["run", "-e", "return 1", "--preview"])["preview"]["path"].take();
    assert!(Path::new(picture.as_str().unwrap()).is_file());

    assert_eq!(here.ma(&["run", "-e", "return 1", "--preview", "--view", "all"])["preview"]["view"], "all");
    assert!(here.0.join(".mahito/previews/part-all.png").is_file());

    for (out, code) in [("../part.step", "OUTSIDE_PROJECT"), ("part.f3d", "NEEDS_FUSION"), ("part.xyz", "BAD_PARAMS")] {
        assert_eq!(here.fails(&["export", out])["code"], code, "{out}");
    }
    let script = "design.exportManager.execute(design.exportManager.createSTEPExportOptions('/tmp/x.step', root))";
    assert_eq!(here.fails(&["run", "-e", script])["code"], "OUTSIDE_PROJECT");
    let elsewhere = Folder::new();
    let out = elsewhere.0.join("part.step");
    here.ma(&["export", out.to_str().unwrap(), "--allow", "fs"]);
    assert!(out.is_file());
}

/// Takes the author into a STEP file of Mahito's own.
fn by(author: &str, step: &str) -> String {
    let (before, name) = step.split_once("FILE_NAME(").unwrap();
    let after = name.split_once(';').unwrap().1;
    format!("{before}FILE_NAME('part','2024-01-01T00:00:00',('{author}'),(''),'','','');{after}")
}

/// The part is read from its file each time, also where the design is kept: what an answer says goes by what
/// is in the file now.
#[test]
fn a_part_is_imported_from_its_file() {
    let (here, there) = (Folder::new(), Folder::new());
    there.ma(&["new", "Motor"]);
    make_box(&there);
    there.ma(&[
        "run",
        "-e",
        "root.partNumber = 'M-1'; root.description = 'Turns'; root.bRepBodies.item(0).name = 'Case'",
    ]);
    there.ma(&["export", "motor.step"]);
    let made = there.0.join("motor.step");
    let step = std::fs::read_to_string(&made).unwrap();

    here.ma(&["new", "parts/frame"]);
    let far = made.to_str().unwrap();
    assert_eq!(here.fails(&["import", far, "-d", "parts/frame"])["code"], "OUTSIDE_PROJECT");
    assert!(!here.0.join("parts/motor.step").exists());
    let done = here.ma(&["import", far, "-d", "parts/frame", "--allow", "fs"]);
    let told = json!({
        "document": "frame.mahito", "component": "Motor", "part_number": "M-1", "description": "Turns", "bodies": ["Case"],
        "changed": { "components": "+1", "occurrences": "+1", "bodies": "+1", "timeline": "+2", "added": ["Motor:1", "Base Feature1"] },
        "issues": [], "step": 2,
    });
    assert_eq!(done, told);
    let copy = here.0.join("parts/motor.step");
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), step);
    assert!(!here.0.join("parts/.gitignore").exists(), "it is nobody's but ours");
    let label = here.ma(&["history", "-d", "parts/frame"])["steps"][1]["what"].take();
    assert_eq!(label, "import motor.step");
    let part = here.ma(&["inspect", "components", "-d", "parts/frame"])["components"]["items"][1].take();
    assert_eq!(
        (&part["name"], &part["part_number"], &part["description"], &part["file"]),
        (&json!("Motor"), &json!("M-1"), &json!("Turns"), &json!("motor.step"))
    );

    // Kept or not, a file that is gone is told, and one that is back is used.
    let look = || {
        let seen = here.ma(&["measure", "-d", "parts/frame"]);
        (seen["bodies"].as_array().unwrap().len(), seen["issues"][0]["message"].as_str().unwrap_or_default().to_owned())
    };
    assert_eq!(look(), (1, String::new()));
    std::fs::remove_file(&copy).unwrap();
    for _ in 0..2 {
        assert_eq!(look(), (0, "motor.step cannot be read: there is no such file.".into()));
    }
    std::fs::write(&copy, step.replace("CARTESIAN_POINT('',(40.", "CARTESIAN_POINT('',(41.")).unwrap();
    assert_eq!(look(), (0, "motor.step is no longer the file that was imported.".into()));
    std::fs::write(&copy, &step).unwrap();
    assert_eq!(look(), (1, String::new()));

    // Another with the same name is not written over, and one that cannot be read is not left there.
    std::fs::write(&made, step.replace("'Turns'", "'Turns well'")).unwrap();
    assert_eq!(here.fails(&["import", far, "-d", "parts/frame", "--allow", "fs"])["code"], "BAD_PARAMS");
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), step);
    // It is not in the document then, so nothing that a push does would help.
    let wide = step.replacen("CARTESIAN_POINT('',(40.", "CARTESIAN_POINT('',(47.", 1);
    std::fs::write(here.0.join("parts/wide.step"), wide).unwrap();
    let refused = here.fails(&["import", "parts/wide.step", "-d", "parts/frame"]);
    let hint = refused["hint"].as_str().unwrap();
    assert!(hint.contains("ma fusion run") && !hint.contains("ma push"), "{refused:#}");
    std::fs::write(there.0.join("broken.step"), "ISO-10303-21;").unwrap();
    let broken = there.0.join("broken.step");
    here.fails(&["import", broken.to_str().unwrap(), "-d", "parts/frame", "--allow", "fs"]);
    assert!(!here.0.join("parts/broken.step").exists());
    assert_eq!(here.ma(&["history", "-d", "parts/frame"])["steps"].as_array().unwrap().len(), 2);
}

/// What a supplier lets nobody pass on stays out of version control, and an export says it is in there.
#[test]
fn the_part_of_a_supplier_is_kept_out_of_git() {
    let here = Folder::new();
    here.ma(&["new", "frame"]);
    make_box(&here);
    here.ma(&["export", "box.step"]);
    let name = "6661K82_Ball Bearing [1].STEP";
    let step = std::fs::read_to_string(here.0.join("box.step")).unwrap();
    let step = step.replace("DATA;\n", "DATA;\n#99999=GEOMETRIC_CURVE_SET('',());\n");
    std::fs::write(here.0.join(name), by("McMaster-Carr", &step)).unwrap();
    std::fs::write(here.0.join(".gitignore"), "target").unwrap();
    let ignored = || std::fs::read_to_string(here.0.join(".gitignore")).unwrap();

    let done = here.ma(&["import", name]);
    assert_eq!((&done["part_number"], &done["description"]), (&json!("6661K82"), &json!("Ball Bearing [1]")));
    assert_eq!((&done["kept_out_of_git"], &done["left_out"]), (&json!([name]), &json!({ name: ["curves"] })));
    // Whoever comes later did not see that.
    let seen = here.ma(&["inspect", "summary", "components"]);
    assert_eq!(seen["summary"]["left_out"], json!({ name: ["curves"] }), "{seen:#}");
    assert_eq!(seen["components"]["items"][1]["left_out"], json!(["curves"]), "{seen:#}");
    assert_eq!(ignored(), "target\n/6661K82_Ball\\ Bearing\\ \\[1].STEP\n");
    if let Ok(git) = Command::new("git").args(["init", "-q"]).current_dir(&here.0).status()
        && git.success()
    {
        let git = Command::new("git").args(["check-ignore", "-q", name]).current_dir(&here.0).status().unwrap();
        assert!(git.success(), "git reads it as it is meant");
    }
    // Once is enough.
    assert!(here.ma(&["import", name]).get("kept_out_of_git").is_none());
    assert_eq!(ignored().lines().count(), 2);
    // Unless it was taken out since. A script is told the same as the command.
    let script = "const m = app.importManager; m.importToTarget2(m.createSTEPImportOptions(ma.params.f), root).count";
    let param = format!("f={name}");
    std::fs::write(here.0.join(".gitignore"), "target\n").unwrap();
    let done = here.ma(&["run", "-e", script, "--param", &param, "--probe"]);
    assert_eq!(done["left_out"], json!({ name: ["curves"] }));
    let done = here.ma(&["run", "-e", script, "--param", &param]);
    assert_eq!((&done["kept_out_of_git"], &done["left_out"]), (&json!([name]), &json!({ name: ["curves"] })));
    here.ma(&["undo"]);

    let suppliers = |args: &[&str]| here.ma(args)["suppliers"].take();
    let bearing =
        |component: &str| json!({ "component": component, "part_number": "6661K82", "supplier": "McMaster-Carr" });
    assert_eq!(suppliers(&["export", "all.step"]), json!([bearing("frame (1)"), bearing("frame (2)")]));
    assert_eq!(suppliers(&["export", "one.stl", "--component", "frame (1)"]), json!([bearing("frame (1)")]));
    std::fs::remove_file(here.0.join(name)).unwrap();
    assert_eq!(suppliers(&["export", "all.step"]), json!(null), "it is not in there now");
    let issues = here.ma(&["inspect", "issues"]);
    assert!(issues["issues"].to_string().contains("It is 6661K82 from McMaster-Carr: download it there."), "{issues}");
}

/// Whose part it is goes by what is in the file, not by whether one of its name was there.
#[test]
fn a_part_of_a_supplier_in_the_place_of_another_is_kept_out_of_git() {
    let here = Folder::new();
    here.ma(&["new", "frame"]);
    make_box(&here);
    here.ma(&["export", "part.step"]);
    let step = std::fs::read_to_string(here.0.join("part.step")).unwrap();
    assert!(here.ma(&["import", "part.step"]).get("kept_out_of_git").is_none());
    std::fs::write(here.0.join("part.step"), by("McMaster-Carr", &step)).unwrap();
    let done = here.ma(&["import", "part.step"]);
    assert_eq!(done["kept_out_of_git"], json!(["part.step"]));
    assert!(done["notes"][0].as_str().unwrap().contains("`git rm --cached`"), "{done:#}");
    assert_eq!(text_of(&here, ".gitignore"), "/part.step\n");
}

/// Git runs programs that the settings of a project name, and those can come from somebody else.
#[cfg(unix)]
#[test]
fn an_import_does_not_run_git() {
    use std::os::unix::fs::PermissionsExt;
    let here = Folder::new();
    here.ma(&["new", "frame"]);
    make_box(&here);
    here.ma(&["export", "box.step"]);
    let step = text_of(&here, "box.step");
    std::fs::write(here.0.join("part.step"), by("McMaster-Carr", &step)).unwrap();
    std::fs::create_dir(here.0.join("bin")).unwrap();
    let git = here.0.join("bin/git");
    std::fs::write(&git, format!("#!/bin/sh\n: > '{}'\n", here.0.join("ran").display())).unwrap();
    std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
    let done = here.command().env("PATH", here.0.join("bin")).args(["import", "part.step"]).output().unwrap();
    assert!(done.status.success() && here.0.join(".gitignore").exists());
    assert!(!here.0.join("ran").exists());
}

/// A project can come from somebody else, with a link where its `.gitignore` should be.
#[cfg(unix)]
#[test]
fn a_link_leads_no_import_out_of_the_project() {
    let (here, there) = (Folder::new(), Folder::new());
    here.ma(&["new", "frame"]);
    make_box(&here);
    here.ma(&["export", "box.step"]);
    let step = std::fs::read_to_string(here.0.join("box.step")).unwrap();
    std::fs::write(here.0.join("part.step"), by("McMaster-Carr", &step)).unwrap();
    let before = text_of(&here, "frame.mahito");
    for (name, was) in [("notes", Some("mine\n")), ("none", None)] {
        let out = there.0.join(name);
        if let Some(text) = was {
            std::fs::write(&out, text).unwrap();
        }
        std::os::unix::fs::symlink(&out, here.0.join(".gitignore")).unwrap();
        for more in [&["import", "part.step"][..], &["import", "part.step", "--allow", "fs"]] {
            assert_eq!(here.fails(more)["code"], "OUTSIDE_PROJECT");
        }
        assert_eq!(std::fs::read_to_string(&out).ok().as_deref(), was);
        std::fs::remove_file(here.0.join(".gitignore")).unwrap();
    }
    assert_eq!(text_of(&here, "frame.mahito"), before);
    assert_eq!(here.ma(&["import", "part.step"])["kept_out_of_git"], json!(["part.step"]));
}

/// The document can be reached through a link, and `..` from there is not where the link is.
#[cfg(unix)]
#[test]
fn the_gitignore_is_beside_the_file_as_it_really_is() {
    for (file, ignored) in [("a/part.step", "a/.gitignore"), ("part.step", ".gitignore")] {
        let here = Folder::new();
        std::fs::create_dir_all(here.0.join("a/b")).unwrap();
        std::os::unix::fs::symlink("a/b", here.0.join("link")).unwrap();
        here.ma(&["new", "link/frame"]);
        here.ma(&["run", "-d", "link/frame", "-e", BOX]);
        here.ma(&["export", "-d", "link/frame", "box.step"]);
        std::fs::write(here.0.join(file), by("McMaster-Carr", &text_of(&here, "box.step"))).unwrap();
        here.ma(&["import", file, "-d", "link/frame"]);
        assert_eq!(text_of(&here, ignored), "/part.step\n");
        for other in [".gitignore", "a/.gitignore", "a/b/.gitignore"] {
            assert_eq!(here.0.join(other).exists(), other == ignored, "{file}: {other}");
        }
    }
}

/// Git does not follow it, so what is written there leaves nothing out.
#[cfg(unix)]
#[test]
fn a_gitignore_that_is_a_link_is_not_written() {
    let here = Folder::new();
    here.ma(&["new", "frame"]);
    make_box(&here);
    here.ma(&["export", "box.step"]);
    std::fs::write(here.0.join("part.step"), by("McMaster-Carr", &text_of(&here, "box.step"))).unwrap();
    std::fs::write(here.0.join("shared"), "mine\n").unwrap();
    std::os::unix::fs::symlink("shared", here.0.join(".gitignore")).unwrap();
    let (before, error) = (text_of(&here, "frame.mahito"), here.fails(&["import", "part.step"]));
    assert!(error["message"].as_str().unwrap().contains(".gitignore is a link"), "{error:#}");
    assert_eq!((text_of(&here, "shared"), text_of(&here, "frame.mahito")), ("mine\n".into(), before));
}

#[test]
fn a_dxf_is_of_one_flat_thing() {
    let here = Folder::new();
    here.ma(&["new", "part"]);
    make_box(&here);
    let made = here.ma(&["export", "out/part.dxf"]);
    let said = json!([made["format"], made["component"], made["body"], made["view"], made["size_mm"], made["issues"]]);
    assert_eq!(said, json!(["dxf", "part", "Body1", "top", [40, 20], []]));
    let file = std::fs::read(here.0.join("out/part.dxf")).unwrap();
    assert_eq!((made["bytes"].as_u64(), file.ends_with(b"EOF\r\n")), (Some(file.len() as u64), true));
    assert_eq!(here.ma(&["export", "side", "--format", "dxf", "--view", "right"])["size_mm"], json!([20, 10]));
    assert_eq!(here.ma(&["export", "part.dxf", "--sketch", "Sketch1"])["sketch"], "Sketch1");
    assert_eq!(here.fails(&["export", "../part.dxf"])["code"], "OUTSIDE_PROJECT");
    for (args, says) in [
        (["part.dxf", "--sketch", "Sketch2"], "There are: Sketch1."),
        (["part.dxf", "--body", "Body2"], "There are: Body1."),
        (["part.dxf", "--view", "iso"], "left"),
        (["part.step", "--view", "top"], "Leave them out"),
        (["part.txt", "--view", "top"], "dxf"),
    ] {
        let error = here.fails(&[&["export"], &args[..]].concat());
        assert_eq!(error["code"], "BAD_PARAMS", "{error}");
        assert!(error.to_string().contains(says), "{error}");
    }

    let second = "const s = root.sketches.add(root.xYConstructionPlane)
        s.sketchCurves.sketchCircles.addByCenterRadius(point(9, 1, 0), 1)
        root.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), 3)";
    here.ma(&["run", "-e", second]);
    let error = here.fails(&["export", "part.dxf"]);
    assert_eq!(error["message"], "A dxf is of one flat face, and there are 2 bodies: Body1 in part, Body2 in part.");
    assert_eq!(here.ma(&["export", "part.dxf", "--body", "Body2"])["size_mm"], json!([20, 20]));
    here.ma(&["new", "none"]);
    assert!(here.fails(&["export", "a.dxf", "-d", "none"])["hint"].as_str().unwrap().contains("`sketch`"));

    // An edge that came after its sketch is told, and one that somebody took out is not.
    let later = "const f = root.features.extrudeFeatures, on = (z) => root.bRepBodies.item(0).faces.toArray().sort((a, b) => b.centroid.z - a.centroid.z)[0]
        const s = root.sketches.add(root.xYConstructionPlane); s.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(4, 3, 0))
        f.addSimple(s.profiles.item(0), value(1), 3)
        const h = root.sketches.add(root.xYConstructionPlane); h.sketchCurves.sketchCircles.addByCenterRadius(point(1, 1, 0), 0.5)
        const hole = f.addSimple(h.profiles.item(0), value(1), 1); hole.isSuppressed = true
        root.sketches.add(on()).name = 'on'; hole.isSuppressed = false; root.sketches.add(on()).name = 'new'
        root.sketches.itemByName('new').sketchCurves.sketchCircles.item(0).deleteMe()";
    here.ma(&["new", "later"]);
    here.ma(&["run", "-d", "later", "-e", later]);
    let error = here.fails(&["export", "a.dxf", "-d", "later", "--sketch", "on"]);
    assert_eq!(error["code"], "NEEDS_FUSION");
    assert!(error["message"].as_str().unwrap().contains("(15.000, 10.000, 10.000) mm"), "{error}");
    here.ma(&["export", "a.dxf", "-d", "later", "--sketch", "new"]);

    // A part is the same wherever it is placed, and however often. What is in a component is found by its name.
    let placed = "const at = adsk.core.Matrix3D.create(); at.setToRotation(1, vector(1, 2, 3), point(4, 5, 6))
        const arm = root.occurrences.addNewComponent(at); arm.component.name = 'arm'
        const pad = arm.component.occurrences.addNewComponent(at).component; pad.name = 'pad'
        const s = pad.sketches.add(pad.xYConstructionPlane); s.name = 'own'
        s.sketchCurves.sketchLines.addTwoPointRectangle(point(1, 1, 0), point(4, 3, 0))
        pad.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), 3)
        root.occurrences.addExistingComponent(arm.component, adsk.core.Matrix3D.create())";
    here.ma(&["run", "-d", "none", "-e", placed]);
    for args in
        [vec![], vec!["--component", "arm"], vec!["--view", "top"], vec!["--component", "arm", "--sketch", "own"]]
    {
        let made = here.ma(&[&["export", "a.dxf", "-d", "none"], &args[..]].concat());
        assert_eq!((&made["component"], &made["size_mm"]), (&json!("pad"), &json!([30, 20])), "{args:?}");
        let file = std::fs::read_to_string(here.0.join("a.dxf")).unwrap();
        assert!(file.contains("$EXTMIN\r\n 10\r\n10.0\r\n 20\r\n10.0\r\n"), "{args:?}: it is not where it was drawn");
    }
}

#[test]
fn mistakes_are_explained() {
    let here = Folder::new();
    here.ma(&["new", "part"]);
    for (script, code, says) in [
        ("return root.bodys", "NO_MEMBER", "bRepBodies"),
        ("return root.features.loftFeatures", "NO_MEMBER", "ma fusion run"),
        ("return (1", "SYNTAX_ERROR", "ends before"),
        ("root.sketches.add('XY')", "TYPE_ERROR", "planarEntity"),
        ("for (;;) {}", "LIMIT", ""),
    ] {
        let failed = here.fails(&["run", "-e", script, "--timeout-ms", "300"]);
        assert_eq!(failed["code"], code, "{failed:#}");
        assert!(failed.to_string().contains(says), "{failed:#}");
    }
    assert!(
        here.ma(&["describe", "extrudefeatures"])["methods"].to_string().contains("createInput(profile, operation)")
    );
    let listed = here.ma(&["describe", "adsk.fusion.FeatureOperations"]).to_string();
    assert!(listed.contains("CutFeatureOperation"), "{listed}");
    let parameters = here.ma(&["inspect", "parameters"]);
    assert!(parameters.get("components").is_none(), "{parameters}");
    assert!(here.ma(&["describe", "adsk.core.Point3D.create"])["signature"].as_str().unwrap().starts_with("create(x"));
    assert_eq!(here.fails(&["push"])["code"], "NOT_RUNNING");
    let mistyped = here.fails(&["measure", "plate"]);
    assert_eq!(
        (&mistyped["code"], &mistyped["message"]),
        (&json!("BAD_PARAMS"), &json!("unexpected argument 'plate' found"))
    );
    let shown = here.command().args(["run", "-e", "return nope"]).output().unwrap();
    assert_eq!(shown.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&shown.stderr).starts_with("error[SCRIPT_ERROR]: "));
}

/// A change goes through even if a feature loses what it stands on. That is told every time after,
/// and such a document is not pushed.
#[test]
fn a_feature_that_lost_its_ground_is_an_issue() {
    let here = Folder::new();
    here.ma(&["new", "part"]);
    make_box(&here);
    here.ma(&[
        "run",
        "-e",
        "const s = root.sketches.add(root.xYConstructionPlane)
        s.sketchCurves.sketchCircles.addByCenterRadius(point(1, 0.5, 0), 0.2)
        const X = root.features.extrudeFeatures
        X.addSimple(s.profiles.item(0), value('10 mm'), adsk.fusion.FeatureOperations.CutFeatureOperation).name = 'Hole'
        const rim = root.bRepBodies.item(0).edges.toArray().filter((e) => e.geometry.curveType === adsk.core.Curve3DTypes.Circle3DCurveType)
        const input = root.features.chamferFeatures.createInput2()
        input.chamferEdgeSets.addEqualDistanceChamferEdgeSet(collection(rim), value('0.5 mm'), true)
        root.features.chamferFeatures.add(input)",
    ]);
    let changed = here.ma(&["run", "-e", "root.features.itemByName('Hole').isSuppressed = true"]);
    assert_eq!((&changed["issues"][0]["name"], &changed["issues"][0]["state"]), (&json!("Chamfer1"), &json!("error")));
    assert_eq!(here.ma(&["inspect", "issues"])["issues"]["count"], 1);
    for args in [&["export", "part.step"][..], &["measure"], &["preview"], &["interference"]] {
        assert_eq!(here.ma(args)["issues"], changed["issues"], "{args:?}");
    }
    assert!(here.0.join("part.step").is_file());
    assert_eq!(here.ma(&["undo"])["issues"], json!([]));
    assert_eq!(here.ma(&["redo"])["issues"], changed["issues"]);
    assert_eq!(here.fails(&["push"])["code"], "MODEL_ERROR");
    // With nothing left to write, it still says why.
    here.ma(&["run", "-e", "root.features.extrudeFeatures.item(0).isSuppressed = true"]);
    let nothing = here.fails(&["export", "none.step"]);
    assert_eq!(nothing["code"], "MODEL_ERROR");
    assert!(nothing["hint"].as_str().is_some_and(|says| says.contains("Chamfer1: ")), "{nothing:#}");
    here.ma(&["undo"]);
    let mended = here.ma(&["run", "-e", "root.features.itemByName('Hole').isSuppressed = false"]);
    assert_eq!(mended["issues"], json!([]));
}

/// A plate with a hole that nothing holds in place, and a pin beside it.
const PLATE: &str = "const F = adsk.fusion.FeatureOperations, round = (name, x, y, r) => {
  const s = root.sketches.add(root.xYConstructionPlane); s.name = name
  s.sketchCurves.sketchCircles.addByCenterRadius(point(x, y, 0), r); return s.profiles.item(0) }
design.userParameters.add('thick', value('10 mm'), 'mm', '')
const s = root.sketches.add(root.xYConstructionPlane)
s.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(6, 4, 0))
const extrudes = root.features.extrudeFeatures
extrudes.addSimple(s.profiles.item(0), value('thick'), F.NewBodyFeatureOperation).bodies.item(0).name = 'plate'
extrudes.addSimple(round('hole', 1, 2, 0.5), value('10 mm'), F.CutFeatureOperation).name = 'drill'
extrudes.addSimple(round('pin', 9, 2, 1), value('10 mm'), F.NewBodyFeatureOperation).bodies.item(0).name = 'pin'";

/// The shape is the same, and still something was changed.
#[test]
fn a_diff_tells_of_a_part_number() {
    let here = Folder::new();
    here.ma(&["new", "part"]);
    make_box(&here);
    here.ma(&["run", "-e", "root.partNumber = 'A-1'"]);
    let told = here.ma(&["diff"]);
    assert_eq!((&told["same"], &told["components"]), (&json!(true), &json!({ "part": { "part_number": " -> A-1" } })));
    here.ma(&["run", "-e", "root.description = 'a box'; root.partNumber = 'A-2'"]);
    let told = here.ma(&["diff"])["components"].take();
    assert_eq!(told, json!({ "part": { "part_number": "A-1 -> A-2", "description": " -> a box" } }));
    make_box(&here);
    assert!(here.ma(&["diff"]).get("components").is_none());
}

#[test]
fn a_diff_says_what_happened() {
    let here = Folder::new();
    here.ma(&["new", "part"]);
    assert_eq!(here.fails(&["diff"])["code"], "BAD_PARAMS", "there is nothing before the first step");
    here.ma(&["run", "-e", PLATE]);
    let after = |script: &str| {
        here.ma(&["run", "-e", script]);
        here.ma(&["diff"])
    };
    let near = |json: &Json, wanted: f64| (json.as_f64().unwrap() - wanted).abs() < 1e-5;
    let round = std::f64::consts::PI * 0.25;

    let thicker = after("design.userParameters.itemByName('thick').expression = '12 mm'");
    let plate = &thicker["bodies"]["changed"][0];
    assert_eq!((&thicker["same"], &thicker["bodies"]["same"]), (&json!(false), &json!(1)), "{thicker:#}");
    assert_eq!((&plate["body"], &plate["removed"]["volume_cm3"]), (&json!("plate"), &json!(0)));
    // The hole is no deeper than it was.
    assert!(near(&plate["added"]["volume_cm3"], 24.0 * 0.2), "{plate:#}");
    assert_eq!(plate["after"]["bounding_box"]["size_mm"], json!([60.0, 40.0, 12.0]));
    assert_eq!(thicker["parameters"], json!({ "same": 0, "changed": { "thick": "10 mm -> 12 mm" } }));
    assert_eq!((&thicker["features"], &thicker["sketches"]), (&json!({ "same": 3 }), &json!({ "same": 3 })));

    // Nothing that is measured of the whole body differs but its centre.
    let hole = "root.sketches.itemByName('hole').sketchCurves.sketchCircles.item(0)";
    let moved = after(&format!("{hole}.centerSketchPoint.move(adsk.core.Vector3D.create(3, 0, 0))"));
    let plate = &moved["bodies"]["changed"][0];
    assert_eq!(plate["before"], plate["after"]);
    for (key, left) in [("added", 0.5), ("removed", 3.5)] {
        assert!(near(&plate[key]["volume_cm3"], round), "{plate:#}");
        assert!(near(&plate[key]["bounding_box"]["min"][0], left), "{plate:#}");
    }
    assert_eq!(moved["sketches"], json!({ "same": 2, "changed": [{ "name": "hole", "changed": ["points"] }] }));

    let rounded = after(
        "const b = root.bRepBodies.itemByName('plate'), i = root.features.filletFeatures.createInput()
        const upright = (e) => e.startVertex && Math.abs(e.startVertex.geometry.z - e.endVertex.geometry.z) > 0.1
        const edges = collection(b.edges.toArray().filter((e) => upright(e) && e.pointOnEdge.y < 0.1))
        i.edgeSetInputs.addConstantRadiusEdgeSet(edges, value('5 mm'), true)
        root.features.filletFeatures.add(i).name = 'corners'",
    );
    assert!(near(&rounded["bodies"]["changed"][0]["removed"]["volume_cm3"], (0.5 - round / 2.0) * 1.2), "{rounded:#}");
    assert_eq!(rounded["features"]["added"], json!([{ "name": "corners", "type": "Fillet" }]));

    let gone = after("root.features.extrudeFeatures.item(2).deleteMe()");
    assert_eq!((&gone["bodies"]["same"], &gone["bodies"]["removed"][0]["body"]), (&json!(1), &json!("pin")));

    let named = after(
        "root.bRepBodies.item(0).name = 'base'; root.features.itemByName('drill').name = 'bore'
        design.userParameters.itemByName('thick').name = 'height'",
    );
    assert_eq!(named["same"], true);
    assert_eq!(named["bodies"], json!({ "same": 0, "renamed": [{ "from": "plate", "to": "base" }] }));
    assert_eq!(named["features"], json!({ "same": 2, "renamed": [{ "from": "drill", "to": "bore" }] }));
    assert_eq!(named["parameters"], json!({ "same": 0, "renamed": [{ "from": "thick", "to": "height" }] }));

    // Two steps by their numbers, either way round, and a step with itself.
    let since = here.ma(&["diff", "2"]);
    assert_eq!((&since["before"]["step"], &since["after"]["step"]), (&json!(2), &json!(7)));
    assert_eq!(since["bodies"]["changed"][0]["was"], "plate");
    assert_eq!(since["parameters"]["changed"], json!({ "height": "10 mm -> 12 mm" }));
    assert_eq!(here.ma(&["diff", "4", "3"])["bodies"]["changed"][0]["removed"]["bounding_box"]["min"][0], 0.5);
    let nothing = here.ma(&["diff", "7"]);
    assert_eq!((&nothing["same"], &nothing["bodies"]), (&json!(true), &json!({ "same": 1 })));

    // A feature that fails takes its body with it, and the answer says that this is why.
    let failed =
        after(&format!("{hole}.deleteMe(); root.sketches.item(0).sketchCurves.sketchLines.item(0).deleteMe()"));
    let lost = &failed["bodies"]["removed"][0];
    assert_eq!(lost["body"], "base");
    assert!(lost["because"].as_str().unwrap().starts_with("Extrude1: "), "{failed:#}");
    assert_eq!(failed["issues"][0]["name"], "Extrude1");

    // Nothing of this is kept: what was undone can still be done again, also after an edit by hand.
    here.ma(&["undo"]);
    let kept = |name: &str| text_of(&here, name);
    let (index, file) = (kept(".mahito/history/part/index.json"), kept("part.mahito"));
    assert_eq!(here.ma(&["diff"])["after"]["step"], 7);
    std::fs::write(here.0.join("part.mahito"), file.replace("\"12 mm\"", "\"none\"")).unwrap();
    let broken = here.ma(&["diff", "--preview"]);
    assert_eq!((&broken["before"]["step"], &broken["after"]["step"]), (&json!(7), &Json::Null));
    for part in [&broken["after"], &broken["bodies"], &broken["preview"]] {
        assert!(part["problem"].is_string(), "{broken:#}");
    }
    assert_eq!(broken["parameters"]["changed"], json!({ "height": "12 mm -> none" }));
    std::fs::write(here.0.join("part.mahito"), &file).unwrap();
    assert_eq!(kept(".mahito/history/part/index.json"), index);
    assert_eq!(here.ma(&["redo"])["steps"], 1);

    here.ma(&["undo"]);
    let wider = after(&format!("{hole}.radius = 0.6"));
    assert_eq!(wider["sketches"]["changed"], json!([{ "name": "hole", "changed": ["radii"] }]));
    let more = after(&format!(
        "{hole}.centerSketchPoint.move(adsk.core.Vector3D.create(0.5, 0, 0))
        root.sketches.itemByName('hole').sketchCurves.sketchCircles.addByCenterRadius(point(20, 0, 0), 1)"
    ));
    assert_eq!(more["sketches"]["changed"], json!([{ "name": "hole", "changed": ["curves", "points"] }]));

    let curves = "root.sketches.itemByName('free').sketchCurves";
    after(
        "const s = root.sketches.add(root.xYConstructionPlane), c = s.sketchCurves; s.name = 'free'
        c.sketchEllipticalArcs.addByAngle(point(0, 0, 0), adsk.core.Vector3D.create(3, 0, 0), adsk.core.Vector3D.create(0, 1, 0), 0, 1)
        c.sketchEllipses.add(point(0, 9, 0), point(3, 9, 0), point(0, 10, 0))
        c.sketchFittedSplines.add(collection([point(0, 20, 0), point(1, 21, 0), point(3, 20, 0)]))",
    );
    for (edit, what) in [
        ("sketchEllipses.item(0).centerSketchPoint.move(adsk.core.Vector3D.create(1, 0, 0))", "points"),
        ("sketchFittedSplines.item(0).fitPoints.item(1).move(adsk.core.Vector3D.create(0, 1, 0))", "points"),
        ("sketchFittedSplines.item(0).isClosed = true", "curves"),
    ] {
        let edited = after(&format!("{curves}.{edit}"));
        assert_eq!(edited["sketches"]["changed"], json!([{ "name": "free", "changed": [what] }]), "{edit}");
    }
}

/// Boxes and cylinders on the ground, for the operations 1 cut, 3 new body.
const SOLIDS: &str = "const solid = (draw, z, how, name) => {
  const s = root.sketches.add(root.xYConstructionPlane); draw(s.sketchCurves)
  const f = root.features.extrudeFeatures.addSimple(s.profiles.item(0), value(z), how)
  if (name) f.bodies.item(0).name = name; return f }
const box = (x, y, X, Y, z, how, name) =>
  solid((c) => c.sketchLines.addTwoPointRectangle(point(x, y, 0), point(X, Y, 0)), z, how, name)
const body = () => root.bRepBodies.item(0)
const faces = (of) => body().faces.toArray().filter(of), edges = (of) => body().edges.toArray().filter(of)
";

/// Two pieces of a face or an edge, or two regions between the same curves, have one name. Which of
/// them a feature is on was changed; where they are was not.
#[test]
fn a_diff_sees_that_a_feature_is_on_another_piece() {
    // How each is made, the piece it is on by a number, and what the diff calls the difference.
    let bar = "design.userParameters.add('wide', value('100 mm'), 'mm', ''); design.userParameters.add('deep', value('10 mm'), 'mm', '')
      const s = root.sketches.add(root.xYConstructionPlane), l = s.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(10, 2, 0))
      const D = adsk.fusion.DimensionOrientations, a = l.item(0)
      s.geometricConstraints.addCoincident(a.startSketchPoint, s.originPoint)
      s.geometricConstraints.addHorizontal(a); s.geometricConstraints.addVertical(l.item(1))
      s.geometricConstraints.addHorizontal(l.item(2)); s.geometricConstraints.addVertical(l.item(3))
      s.sketchDimensions.addDistanceDimension(a.startSketchPoint, a.endSketchPoint, D.HorizontalDimensionOrientation, point(5, -1, 0)).parameter.expression = 'wide'
      root.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), 3)";
    let slot = format!("{SOLIDS}{bar}\nbox(4, 1, 5, 3, 2, 1)");
    let notch = format!("{SOLIDS}{bar}\nbox(4, -1, 5, 1, 2, 1)");
    let circles = "const s = root.sketches.add(root.xYConstructionPlane)
      design.userParameters.add('wide', value('10 mm'), 'mm', '')
      for (const x of [0, 1.2]) s.sketchCurves.sketchCircles.addByCenterRadius(point(x, 0, 0), 1)";
    let shell =
        "const i = root.features.shellFeatures.createInput(collection([faces((f) => Math.abs(f.centroid.y - 2) < 1e-6)
        .sort((p, q) => p.centroid.x - q.centroid.x)[ma.params.at]]), false)
      i.insideThickness = value('1 mm'); root.features.shellFeatures.add(i).name = 'it'";
    let chamfer = "const at = (e) => e.pointOnEdge, i = root.features.chamferFeatures.createInput2()
      const front = edges((e) => Math.abs(at(e).y) < 1e-6 && Math.abs(at(e).z - 1) < 1e-6).sort((p, q) => at(p).x - at(q).x)
      i.chamferEdgeSets.addEqualDistanceChamferEdgeSet(collection([front[ma.params.at]]), value('1 mm'), false)
      root.features.chamferFeatures.add(i).name = 'it'";
    let extrude = "const regions = root.sketches.item(0).profiles.toArray()
        .sort((p, q) => p.areaProperties().centroid.x - q.areaProperties().centroid.x)
      root.features.extrudeFeatures.addSimple(regions[ma.params.at], value(1), 3).name = 'it'";
    for (made, piece, key) in [(&*slot, shell, "faces"), (&notch, chamfer, "sets"), (circles, extrude, "profiles")] {
        let here = Folder::new();
        here.ma(&["new", "part"]);
        here.ma(&["run", "-e", made]);
        let on = |at: &str| here.ma(&["run", "--param", at, "-e", &format!("{SOLIDS}{piece}")]);
        on("at=0");
        let first = text_of(&here, "part.mahito");
        // What it is on moves and grows, and is still the same.
        here.ma(&[
            "run",
            "-e",
            "design.userParameters.itemByName('wide').expression = '140 mm'
          const c = root.sketches.item(0).sketchCurves.sketchCircles
          if (c.count) c.item(1).centerSketchPoint.move(adsk.core.Vector3D.create(0.3, 0, 0))",
        ]);
        let moved = here.ma(&["diff"]);
        assert!(moved["bodies"]["changed"].is_array(), "{moved:#}");
        assert_eq!(moved["features"]["changed"], Json::Null, "{moved:#}");
        // The same feature, on the other piece by an edit of the file.
        here.ma(&["undo"]);
        here.ma(&["undo"]);
        on("at=1");
        let other: Json = serde_json::from_str(&text_of(&here, "part.mahito")).unwrap();
        let mut edited: Json = serde_json::from_str(&first).unwrap();
        let last = edited["timeline"].as_array().unwrap().len() - 1;
        edited["timeline"][last][key] = other["timeline"][last][key].clone();
        std::fs::write(here.0.join("part.mahito"), &first).unwrap();
        here.ma(&["history"]);
        std::fs::write(here.0.join("part.mahito"), edited.to_string()).unwrap();
        let diff = here.ma(&["diff"]);
        assert_eq!(diff["features"]["changed"][0]["changed"], json!([key]), "{diff:#}");
        assert_eq!(diff["features"]["changed"][0]["name"], "it");
        // And made again under its name.
        here.ma(&["run", "-e", "root.features.item(root.features.count - 1).deleteMe()"]);
        on("at=0");
        let diff = here.ma(&["diff", &(here.ma(&["history"])["steps"].as_array().unwrap().len() - 2).to_string()]);
        assert_eq!(diff["features"]["changed"][0]["changed"], json!([key]), "{diff:#}");
    }
}

/// A slot that gets deep enough to cut a plate in two puts the piece on the lists of the cuts after it. They
/// are still the same cuts.
#[test]
fn a_diff_leaves_out_the_pieces_that_a_list_got() {
    let here = Folder::new();
    here.ma(&["new", "part"]);
    let script = |cut: &str| {
        format!(
            r#"const all = root.features.extrudeFeatures
        const box = (x0, y0, x1, y1, h, op, bodies) => {{ const s = root.sketches.add(root.xYConstructionPlane); s.sketchCurves.sketchLines.addTwoPointRectangle(point(x0, y0, 0), point(x1, y1, 0))
          const input = all.createInput(s.profiles.item(0), op); input.setDistanceExtent(false, value(h)); if (bodies) input.participantBodies = bodies; return all.add(input) }}
        {cut}"#
        )
    };
    here.ma(&[
        "run",
        "-e",
        &script("box(0, 0, 10, 2, '10 mm', 3); box(4, -1, 4.5, 3, '5 mm', 1); box(0, 1.6, 10, 1.8, '3 mm', 1)"),
    ]);
    here.ma(&["run", "-e", "root.features.extrudeFeatures.item(1).extentOne.distance.expression = '10 mm'"]);
    let changed = here.ma(&["diff"])["features"]["changed"].clone();
    assert_eq!(changed.as_array().map(Vec::len), Some(1), "{changed:#}");
    assert_eq!(changed[0]["name"], "Extrude2");
    // Another list is a change, though the feature has the same name.
    here.ma(&[
        "run",
        "-e",
        &script("all.item(2).deleteMe(); box(0, 1.6, 10, 1.8, '3 mm', 1, [root.bRepBodies.item(0)]).name = 'Extrude3'"),
    ]);
    let changed = here.ma(&["diff"])["features"]["changed"].clone();
    assert_eq!(
        (&changed[0]["name"], &changed[0]["changed"]),
        (&json!("Extrude3"), &json!(["bodies", "profiles"])),
        "{changed:#}"
    );
}

/// A cut that goes deeper gives an edge another name, and what is drawn from that edge finds it by where
/// it is. That is no change to the drawing.
#[test]
fn a_diff_leaves_out_what_an_earlier_feature_renamed() {
    let here = Folder::new();
    here.ma(&["new", "part"]);
    let parity = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../parity");
    let read = |name: &str| std::fs::read_to_string(parity.join(name)).unwrap();
    here.ma(&["run", "-e", &format!("{}\n{}", read("lib.js"), read("cases/lug_moves.js"))]);
    here.ma(&["run", "-e", "design.allParameters.itemByName('d4').expression = '15 mm'"]);
    let diff = here.ma(&["diff"]);
    assert_eq!(diff["sketches"]["changed"], Json::Null, "{diff:#}");
    assert_eq!(diff["features"]["changed"][0]["set"], json!({ "d4": "10 mm -> 15 mm" }));
}

/// The thread follows a shaft that moves, so only another thread or length is a change to it.
#[test]
fn a_diff_tells_another_thread() {
    let here = Folder::new();
    here.ma(&["new", "bolt"]);
    here.ma(&[
        "run",
        "-e",
        "const F = adsk.fusion, s = root.sketches.add(root.xYConstructionPlane)
        s.sketchCurves.sketchCircles.addByCenterRadius(point(0, 0, 0), mm(5))
        root.features.extrudeFeatures.addSimple(s.profiles.item(0), value('30 mm'), 3)
        const side = root.bRepBodies.item(0).faces.toArray().find((f) => f.geometry.radius)
        const info = F.ThreadInfo.create(false, false, 'ISO Metric profile', 'M10x1.5', '6g', true)
        const i = root.features.threadFeatures.createInput(collection([side]), info)
        i.isFullLength = false; i.threadLength = value('20 mm'); root.features.threadFeatures.add(i)",
    ]);
    let after = |script: &str| {
        here.ma(&["run", "-e", script]);
        here.ma(&["diff"])
    };
    let thread = "root.features.threadFeatures.item(0)";
    let moved = after(
        "root.sketches.item(0).sketchCurves.sketchCircles.item(0).centerSketchPoint.move(adsk.core.Vector3D.create(1, 0, 0))",
    );
    assert_eq!(moved["features"], json!({ "same": 2 }), "{moved:#}");
    let shorter = after(&format!("{thread}.threadLength.expression = '15 mm'"));
    let set = shorter["features"]["changed"][0]["set"].as_object().unwrap();
    assert_eq!(set.values().collect::<Vec<_>>(), [&json!("20 mm -> 15 mm")], "{shorter:#}");
    let finer = after(&format!("{thread}.threadInfo.threadDesignation = 'M10x1.25'"));
    let changed = json!([{ "name": "Thread1", "type": "Thread", "changed": ["thread"] }]);
    assert_eq!(finer["features"]["changed"], changed, "{finer:#}");
    // It is the shaft that gets another width.
    assert!(finer["bodies"]["changed"][0]["added"]["volume_cm3"].as_f64().unwrap() > 0.0, "{finer:#}");
}

/// Another face lies where the one was that a sketch is on. That is no change to the sketch, which has lost
/// its face and is among the issues.
#[test]
fn a_diff_is_not_misled_by_what_lies_where_a_face_was() {
    let here = Folder::new();
    here.ma(&["new", "part"]);
    let made = format!(
        "{SOLIDS}design.userParameters.add('h', value('10 mm'), 'mm', ''); box(0, 0, 6, 4, 'h', 3)
        const top = () => faces(() => true).sort((p, q) => q.centroid.z - p.centroid.z)[0]
        const s = root.sketches.add(top())
        s.sketchCurves.sketchLines.addTwoPointRectangle(point(1, 1, 0), point(3, 3, 0))
        const small = s.profiles.toArray().sort((p, q) => p.areaProperties().area - q.areaProperties().area)[0]
        root.features.extrudeFeatures.addSimple(small, value('5 mm'), 0).name = 'pad'
        const face = top(), it = root.sketches.add(face); it.name = 'it'
        for (const e of face.edges.toArray()) it.project(e)"
    );
    here.ma(&["run", "-e", &made]);
    here.ma(&[
        "run",
        "-e",
        "design.userParameters.itemByName('h').expression = '15 mm'
        root.features.itemByName('pad').isSuppressed = true",
    ]);
    let diff = here.ma(&["diff"]);
    assert_eq!(diff["sketches"], json!({ "same": 3 }), "{diff:#}");
    assert_eq!(diff["issues"][0]["name"], "it");
}

/// Any number of parameters can be 10 mm: which became which shows where they are used.
#[test]
fn a_diff_follows_a_renamed_parameter_by_its_use() {
    let here = Folder::new();
    here.ma(&["new", "part"]);
    here.ma(&["run", "-e", &format!("{SOLIDS}const p = design.userParameters
        for (const [n, e] of [['spare', '10 mm'], ['thick', '10 mm'], ['gap', '5 mm'], ['base', '2 mm'], ['twice', '2 * base'], ['old', '3 mm'], ['kept', '3 mm']])
          p.add(n, value(e), 'mm', '')
        box(0, 0, 2, 2, 'thick', 3); box(4, 0, 6, 2, 'twice + thick', 3); box(8, 0, 9, 1, 'old', 3)")]);
    here.ma(&[
        "run",
        "-e",
        "const p = design.userParameters, n = (name) => p.itemByName(name)
        n('spare').deleteMe(); n('gap').deleteMe(); p.add('wall', value('5 mm'), 'mm', '')
        n('thick').name = 'height'; n('twice').name = 'double'; n('base').name = 'low'
        root.features.extrudeFeatures.item(2).extentOne.distance.expression = 'kept'; n('old').deleteMe()",
    ]);
    let diff = here.ma(&["diff"]);
    let parameters = &diff["parameters"];
    let changed = json!([{ "name": "Extrude3", "type": "Extrude", "set": { "d5": "old -> kept" } }]);
    assert_eq!(diff["features"], json!({ "same": 2, "changed": changed }), "{diff:#}");
    assert_eq!(parameters["removed"], json!({ "spare": "10 mm", "gap": "5 mm", "old": "3 mm" }), "{diff:#}");
    assert_eq!(parameters["added"], json!({ "wall": "5 mm" }));
    let mut renamed: Vec<_> =
        parameters["renamed"].as_array().unwrap().iter().map(|r| r["from"].as_str().unwrap()).collect();
    renamed.sort_unstable();
    assert_eq!(renamed, ["base", "thick", "twice"], "{diff:#}");
    assert_eq!(parameters["changed"], Json::Null);
}

/// Taking two corners of three away leaves nothing between them but an edge, which is no solid.
#[test]
fn a_diff_tells_of_what_it_cannot_subtract() {
    let here = Folder::new();
    here.ma(&["new", "part"]);
    let boxes = "const box = (x, y, X, Y, how) => { const s = root.sketches.add(root.xYConstructionPlane)
        s.sketchCurves.sketchLines.addTwoPointRectangle(point(x, y, 0), point(X, Y, 0))
        return root.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), how) }";
    here.ma(&["run", "-e", &format!("{boxes}\nbox(0, 0, 2, 2, 3); box(1, 1, 3, 3, 1); box(5, 0, 6, 1, 3)")]);
    here.ma(&["run", "-e", &format!("{boxes}\nbox(1, -1, 3, 3, 1); box(-1, 1, 3, 3, 1); box(5, 0, 6, 0.5, 1)")]);
    let diff = here.ma(&["diff", "--preview"]);
    let [corner, other] = [0, 1].map(|i| &diff["bodies"]["changed"][i]);
    assert!(corner["problem"].as_str().unwrap().contains("touch itself along an edge"), "{diff:#}");
    assert_eq!((&corner["before"]["volume_cm3"], &corner["after"]["volume_cm3"]), (&json!(3.0), &json!(1.0)));
    assert!(corner["only_before"].as_str().unwrap().contains("a Plane face"));
    assert_eq!(other["removed"]["volume_cm3"], 0.5);
    assert!(Path::new(diff["preview"]["path"].as_str().unwrap()).ends_with(".mahito/previews/part-diff-iso.png"));
    // Who says from where wants a picture.
    let above = here.ma(&["diff", "--view", "top"]);
    assert!(Path::new(above["preview"]["path"].as_str().unwrap()).ends_with(".mahito/previews/part-diff-top.png"));
    assert_eq!(here.ma(&["diff"])["preview"], Json::Null);
}

/// The guide's recipes, one after another, as somebody following them would.
#[test]
fn the_recipes_work() {
    let here = Folder::new();
    here.ma(&["new", "plate"]);
    let page = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/guide/recipes.md")).unwrap();
    let scripts: Vec<&str> = page.split("```js\n").skip(1).map(|part| part.split("```").next().unwrap()).collect();
    let answers: Vec<Json> = scripts.iter().map(|script| here.ma(&["run", "-e", script])).collect();
    assert!(answers.iter().all(|a| a["issues"] == json!([])));
    let results: Vec<&Json> = answers.iter().map(|a| &a["result"]).collect();
    assert_eq!(results[0], &json!({ "constrained": true, "profiles": 1 }));
    assert!((results[1]["volume"].as_f64().unwrap() - 6.0).abs() < 1e-9);
    assert_eq!(results[2]["faces"], 7);
    assert_eq!(results[3]["faces"], 7 + 4 * 3);
    assert_eq!(results[4]["edges"], 4);
    assert!((results[5]["width_mm"].as_f64().unwrap() - 60.0).abs() < 1e-9);
    assert_eq!(results[6]["arm_z"], json!([1, 2]));
    assert_eq!(results[7]["faces"], 5);
    assert_eq!(results[8]["faces"], 8);
    assert_eq!(results[9]["thread"], "Thread1");
    for (key, wide) in [("shaft_mm", 9.85), ("hole_mm", 4.234)] {
        assert!((results[9][key].as_f64().unwrap() - wide).abs() < 1e-3, "{}", results[9]);
    }
}

/// Saved to a file, what `ma guide skill` prints has to be a skill, which an agent knows by its front matter.
#[test]
fn the_guide_prints_the_skill() {
    let skill = include_str!("../../../skills/mahito/SKILL.md");
    let out = Folder::new().command().args(["guide", "skill"]).output().unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), skill);
    let front = skill.strip_prefix("---\n").and_then(|rest| rest.split_once("\n---\n")).expect("front matter").0;
    assert!(front.lines().any(|line| line == "name: mahito"), "{front}");
    let description = front.lines().find_map(|line| line.strip_prefix("description: ")).expect("a description");
    assert!(!description.is_empty() && description.len() < 1024, "{front}");
}

/// Bars and tubes one above another: some touch, one is in another's way, and one is pressed in tight.
const PARTS: &str = "const at = (x, y, z) => { const m = adsk.core.Matrix3D.create(); m.translation = vector(x, y, z); return m }
const made = (name, z, height, ...radii) => {
  const o = root.occurrences.addNewComponent(at(0, 0, z)), c = o.component; c.name = name
  const s = c.sketches.add(c.xYConstructionPlane)
  for (const r of radii) s.sketchCurves.sketchCircles.addByCenterRadius(point(0, 0, 0), r)
  const p = s.profiles.toArray().find((p) => p.profileLoops.count === radii.length)
  c.features.extrudeFeatures.addSimple(p, value(height), 3)
  return o
}
made('ring', 0, 1, 3, 1)
const pin = made('pin', 0, 2, 1.00001)
const turn = adsk.core.Matrix3D.create(); turn.setToRotation(0.04, vector(0, 0, 1), point(0, 0, 0)); pin.transform2 = turn
made('shaft', 2, 1, 0.5)
made('bead', 2.25, 0.5, 0.25)";

#[test]
fn parts_in_each_others_way_are_found() {
    let here = Folder::new();
    let near = |answer: &Json, name: &str, expected: f64| {
        let got = answer[name].as_f64().unwrap();
        assert!((got - expected).abs() < 1e-9, "{name} is {got}, not {expected}");
    };
    here.ma(&["new", "stack"]);
    here.ma(&["run", "-e", PARTS]);
    let found = here.ma(&["interference"]);
    assert_eq!((&found["compared"], &found["not_checked"]), (&json!(4), &json!([])));
    assert_eq!(found["overlaps"].as_array().unwrap().len(), 2);
    let inside = &found["overlaps"][0];
    assert_eq!((&inside["one"], &inside["two"]), (&json!("shaft:1/Body1"), &json!("bead:1/Body1")));
    // Too thin to say how much, and both commands say that.
    let (tight, same) = (&found["overlaps"][1], here.ma(&["clearance", "pin, ring"]));
    assert_eq!((&tight["one"], &tight["two"]), (&json!("ring:1/Body1"), &json!("pin:1/Body1")));
    assert_eq!((&tight["volume"], &same["volume"], &same["overlap"]), (&Json::Null, &Json::Null, &json!(true)));
    assert!(tight["reason"].as_str().unwrap().contains("too little") && same["reason"] == tight["reason"]);

    // From the rim of the bore to that of the shaft, 0.5 across and 1 up.
    let apart = here.ma(&["clearance", "ring:1/Body1,shaft"]);
    near(&apart, "distance", 1.25_f64.sqrt());
    assert_eq!((&apart["one"], &apart["overlap"]), (&json!("ring:1/Body1"), &json!(false)));
    let touching = here.ma(&["clearance", "pin,shaft"]);
    assert_eq!((&touching["distance"], &touching["overlap"]), (&json!(0), &json!(false)));
    let within = here.ma(&["clearance", "shaft,bead"]);
    assert_eq!((&within["distance"], &within["overlap"]), (&json!(0), &json!(true)));
    assert_eq!(within["volume"], inside["volume"]);

    for (wrong, says) in [("ring", "not 1"), ("ring,cog", "'cog'"), ("ring,ring:1/Body1", "two different")] {
        let message = here.fails(&["clearance", wrong])["message"].to_string();
        assert!(message.contains(says), "{message}");
    }
}

#[test]
fn bodies_with_one_name_are_two_bodies() {
    let here = Folder::new();
    here.ma(&["new", "twins"]);
    let script = "for (const x of [0, 3]) {
  const s = root.sketches.add(root.xYConstructionPlane)
  s.sketchCurves.sketchLines.addTwoPointRectangle(point(x, 0, 0), point(x + 1, 1, 0))
  root.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), 3).bodies.item(0).name = 'twin'
}";
    here.ma(&["run", "-e", script]);
    // Names are numbered now, but a document from before can have the same one twice.
    let file = here.0.join("twins.mahito");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("twin (1)"), "{text}");
    std::fs::write(file, text.replace("twin (1)", "twin")).unwrap();
    let script = "const [one, two] = root.bRepBodies.toArray()
const refused = (...given) => { try { ma.clearance(...given) } catch (e) { return e.message } }
return { distance: ma.clearance(one, two).distance, same: refused(one, one), none: refused(), names: refused('twin', 'twin') }";
    let made = here.ma(&["run", "-e", script])["result"].take();
    assert_eq!(made["distance"], 2, "{made:#}");
    for (name, says) in [("same", "two different"), ("none", "not 0"), ("names", "any of 2")] {
        assert!(made[name].as_str().unwrap().contains(says), "{made:#}");
    }
}

/// Each is named by where it is, also if its component is in several places.
#[test]
fn a_component_in_several_places_is_told_apart() {
    let here = Folder::new();
    here.ma(&["new", "row"]);
    let script =
        "const at = (x) => { const m = adsk.core.Matrix3D.create(); m.translation = vector(x, 0, 0); return m }
const box = (c) => {
  const s = c.sketches.add(c.xYConstructionPlane)
  s.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(2, 1, 0))
  c.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), 3)
}
const first = root.occurrences.addNewComponent(at(10)); first.component.name = 'cube'; box(first.component)
for (const x of [11.5, 1.75]) root.occurrences.addExistingComponent(first.component, at(x))
box(root)";
    here.ma(&["run", "-e", script]);
    let found = here.ma(&["interference"]);
    let told = found["overlaps"].as_array().unwrap().iter();
    let told: Vec<_> = told.map(|o| (o["one"].as_str().unwrap(), o["two"].as_str().unwrap())).collect();
    assert_eq!(told, [("cube:1/Body1", "cube:2/Body1"), ("Body1", "cube:3/Body1")]);
    for (i, expected) in [(0, 0.5), (1, 0.25)] {
        assert!((found["overlaps"][i]["volume"].as_f64().unwrap() - expected).abs() < 1e-9, "{found:#}");
    }
    assert_eq!(here.ma(&["clearance", "cube:1,cube:3"])["overlap"], false);
    let unclear = here.fails(&["clearance", "cube,cube:3"])["message"].to_string();
    assert!(unclear.contains("any of 3: cube:1, cube:2, cube:3"), "{unclear}");
}

/// An arm on a joint: where the joint has it is what counts, not where it was drawn.
#[test]
fn a_joint_moves_what_is_measured() {
    let here = Folder::new();
    here.ma(&["new", "crane"]);
    let script = "const bar = (name, x) => {
  const m = adsk.core.Matrix3D.create(); m.translation = vector(x, 0, 0)
  const o = root.occurrences.addNewComponent(m), c = o.component; c.name = name
  const s = c.sketches.add(c.xYConstructionPlane)
  s.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(4, 1, 0))
  c.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), 3)
  return o
}
const flat = (o, z) => o.bRepBodies.item(0).faces.toArray().find((f) => Math.abs(f.geometry.normal.z) > 0.9 && Math.abs(f.pointOnFace.z - z) < 1e-6)
const spot = (f) => adsk.fusion.JointGeometry.createByPlanarFace(f, null, adsk.fusion.JointKeyPointTypes.CenterKeyPoint)
const base = bar('base', 0), arm = bar('arm', 10)
bar('post', 0).transform2 = (() => { const m = adsk.core.Matrix3D.create(); m.translation = vector(0, 2, 1); return m })()
const input = root.joints.createInput(spot(flat(arm, 0)), spot(flat(base, 1)))
input.setAsRevoluteJointMotion(adsk.fusion.JointDirections.ZAxisJointDirection)
input.isFlipped = true
const joint = root.joints.add(input)
const before = ma.clearance('arm', 'post')
joint.jointMotion.rotationValue = deg(90)
return { before, after: ma.clearance('arm', 'post'), all: ma.interference(), body: ma.clearance(base.bRepBodies.item(0), arm) }";
    let made = here.ma(&["run", "-e", script])["result"].take();
    // Along the base the arm is 1 from the post. Across it, it reaches 2.5 far, 0.5 into the post.
    assert!((made["before"]["distance"].as_f64().unwrap() - 1.0).abs() < 1e-9, "{made:#}");
    assert_eq!((&made["after"]["distance"], &made["after"]["overlap"]), (&json!(0), &json!(true)));
    assert_eq!(made["all"]["overlaps"].as_array().unwrap().len(), 1);
    assert!((made["all"]["overlaps"][0]["volume"].as_f64().unwrap() - 0.5).abs() < 1e-9, "{made:#}");
    assert_eq!((&made["body"]["distance"], &made["body"]["overlap"]), (&json!(0), &json!(false)));
}

/// `ma install` gives this manifest to Fusion, so a release has to raise the version in it too.
#[test]
fn the_add_in_has_the_version_of_ma() {
    let manifest: Json = serde_json::from_str(include_str!("../../../addin/Mahito/Mahito.manifest")).unwrap();
    assert_eq!(manifest["version"], env!("CARGO_PKG_VERSION"));
}

/// What the readme shows, with the numbers it gives.
#[test]
fn the_readme_tells_the_truth() {
    let here = Folder::new();
    let top = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let readme = std::fs::read_to_string(top.join("README.md")).unwrap();
    here.ma(&["new", "bearing-block"]);
    let made = here.ma(&["run", top.join("examples/bearing-block.js").to_str().unwrap()]);
    for number in [&made["result"]["faces"], &made["changed"]["parameters"], &made["changed"]["timeline"]] {
        assert!(readme.contains(&number.to_string()), "{made:#}");
    }
    assert!((made["result"]["volume"].as_f64().unwrap() - 93.716_330_6).abs() < 1e-6 && readme.contains("93.7163306"));
    here.ma(&["new", "plate"]);
    let script = readme.split("```js\n").nth(1).unwrap().split("```").next().unwrap();
    let volume = here.ma(&["run", "-e", script, "-d", "plate"])["result"].as_f64().unwrap();
    assert!((volume - 19.2).abs() < 1e-9);
}

/// The scripts of the larger example still make what the readme says, and none of its parts overlap. Its parts
/// are where they are in Fusion, and after each feature the bodies are what Fusion measured then.
#[test]
fn the_downhill_frame_is_what_fusion_makes_of_it() {
    let here = Folder::new();
    let top = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let scripts = top.join("examples/downhill-frame");
    for script in ["lib.js", "parts.js", "frame.js", "swingarm.js", "linkage.js", "shock.js"] {
        std::fs::copy(scripts.join(script), here.0.join(script)).unwrap();
    }
    here.ma(&["new", "downhill-frame"]);
    for script in ["parts.js", "frame.js", "swingarm.js", "linkage.js", "shock.js"] {
        let made = here.ma(&["run", script]);
        assert_eq!(made["issues"], json!([]), "{script}: {made:#}");
    }
    let parts = here.ma(&["interference"]);
    assert_eq!((&parts["overlaps"], &parts["not_checked"]), (&json!([]), &json!([])), "{parts:#}");
    let readme = std::fs::read_to_string(top.join("README.md")).unwrap();
    let features = here.ma(&["inspect", "timeline", "--limit", "1"])["timeline"]["count"].take();
    assert!(readme.contains(&format!("\"bodies\": {}, \"same\"", parts["compared"])), "{parts:#}");
    assert!(readme.contains(&format!("a timeline of {features} items")), "{features}");

    let read = |name: &str| std::fs::read_to_string(top.join("parity").join(name)).unwrap();
    let golden: Json = serde_json::from_str(&read("golden/downhill-frame.json")).unwrap();
    let made = here.ma(&["run", "--probe", "-e", &read("steps.js")])["result"].take();
    let (made, golden) = (made.as_array().unwrap(), golden.as_array().unwrap());
    assert_eq!(made.len(), golden.len());
    // Fusion measures a body with a free-form edge only so well, and its centre least of all: `y` of the frame's
    // tubes is 5.50462 by integration, 5.504616 in Mahito and 5.504742 in Fusion.
    let numbers = |of: &Json| -> Vec<(f64, f64)> {
        let lists = of["measured"].as_array().unwrap().iter().map(|list| list.as_array().unwrap());
        let limit = |list: &Vec<Json>, i| if list.len() == 6 && i > 2 { 1e-4 } else { 1e-5 };
        lists.flat_map(|l| l.iter().enumerate().map(move |(i, n)| (n.as_f64().unwrap(), limit(l, i)))).collect()
    };
    for (is, was) in made.iter().zip(golden) {
        let (a, b) = (numbers(is), numbers(was));
        let near = a.iter().zip(&b).all(|((a, _), (b, limit))| (a - b).abs() <= limit * b.abs().max(1.0));
        assert!(is["name"] == was["name"] && a.len() == b.len() && near, "{is} is not {was}");
    }
}

#[test]
fn a_server_answers_over_standard_input() {
    let here = Folder::new();
    here.ma(&["new", "part"]);
    let tool = |id: u32, name: &str, arguments: Json| json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": name, "arguments": arguments } });
    let messages = [
        tool(1, "guide", json!({})),
        tool(2, "run", json!({ "code": BOX, "preview": true })),
        tool(3, "call", json!({ "command": "inspect", "params": { "what": "bodies" } })),
        tool(4, "run", json!({ "code": "throw new Error('no')" })),
        tool(5, "call", json!({ "command": "undo" })),
        tool(6, "call", json!({ "command": "diff", "params": { "from": 2, "to": 1, "preview": true } })),
    ];
    let mut server = here.command().arg("mcp").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let input: String = messages.iter().map(|m| format!("{m}\n")).collect();
    server.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let out = server.wait_with_output().unwrap().stdout;
    let answers: Vec<Json> =
        String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let text = |i: usize| answers[i]["result"]["content"][0]["text"].as_str().unwrap().to_owned();
    assert_eq!(answers.len(), 6);
    assert!(text(0).starts_with("# Mahito"));
    assert!(text(1).contains("\"result\": 8"));
    let picture = &answers[1]["result"]["content"][1];
    assert_eq!(picture["mimeType"], "image/png");
    assert!(picture["data"].as_str().unwrap().starts_with("iVBORw0KGgo"));
    assert!(text(2).contains("\"volume_cm3\": 8"));
    assert_eq!(answers[3]["result"]["isError"], true);
    assert!(text(4).contains("\"bodies\": \"-1\""));
    assert!(text(5).contains("\"removed\"") && !text(5).contains("image_base64"));
    assert_eq!(answers[5]["result"]["content"][1]["mimeType"], "image/png");
}

/// From the command line and over MCP, a script's imports are taken from the project folder.
#[test]
fn a_script_imports_files_of_the_project() {
    let here = Folder::new();
    here.ma(&["new", "plate"]);
    std::fs::create_dir(here.0.join("parts")).unwrap();
    let shared = "import { d } from './size.js'\nexport const plate = () => {\n  const s = root.sketches.add(root.xYConstructionPlane)\n  \
                  s.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(d, 2, 0))\n  \
                  return root.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), 0).bodies.item(0)\n}\n\
                  export const typo = () => root.bRepBodys";
    std::fs::write(here.0.join("parts/shared.js"), shared).unwrap();
    std::fs::write(here.0.join("parts/size.js"), "export const d = mm(40)").unwrap();
    let script = "import { plate } from './parts/shared.js'\nreturn Math.round(plate().volume)";
    std::fs::write(here.0.join("parts/plate.js"), script).unwrap();
    assert_eq!(here.ma(&["run", "parts/plate.js"])["result"], 8);

    // An error of the API's in an imported file is at its line there, and changes nothing.
    let error = here.fails(&["run", "-e", "const m = await import('./parts/shared.js')\nm.plate()\nm.typo()"]);
    assert_eq!((&error["code"], &error["details"]["file"]), (&json!("NO_MEMBER"), &json!("parts/shared.js")));
    assert_eq!(error["details"]["line"], 7);
    assert_eq!(here.ma(&["inspect", "bodies"])["bodies"]["count"], 1);
    assert_eq!(here.fails(&["run", "--allow", "fs", "-e", "await import('../x.js')"])["code"], "OUTSIDE_PROJECT");

    let call = json!({ "name": "run", "arguments": { "code": script, "probe": true } });
    let ask = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": call });
    let mut server = here.command().arg("mcp").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    server.stdin.take().unwrap().write_all(format!("{ask}\n").as_bytes()).unwrap();
    let out = String::from_utf8(server.wait_with_output().unwrap().stdout).unwrap();
    assert!(out.contains("\\\"result\\\": 8"), "{out}");
}

/// Over MCP a document that is a link to one outside the project is refused, named in full, by its
/// first name, or not at all.
#[cfg(unix)]
#[test]
fn a_server_stays_inside_the_project() {
    let (here, there) = (Folder::new(), Folder::new());
    let fusion = Fusion::new(&here);
    fusion.change(BOX);
    there.ma(&["new", "secret"]);
    let (secret, link) = (there.0.join("secret.mahito"), |name: &str| here.0.join(name));
    std::os::unix::fs::symlink(&secret, link("link.mahito")).unwrap();
    let refused = |code: &str, calls: &[(&str, Json)]| {
        let call = |(tool, arguments): &(&str, Json)| json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": arguments } });
        let input: String = calls.iter().map(|c| format!("{}\n", call(c))).collect();
        let mut server = here.command().arg("mcp").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        server.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        let out = String::from_utf8(server.wait_with_output().unwrap().stdout).unwrap();
        assert_eq!((out.lines().count(), out.matches(code).count()), (calls.len(), calls.len()), "{out}");
        assert_eq!(there.ma(&["history"])["steps"].as_array().unwrap().len(), 1);
    };
    refused(
        "OUTSIDE_PROJECT",
        &[json!("link.mahito"), json!("link"), Json::Null].map(|d| ("run", json!({ "code": BOX, "document": d }))),
    );

    // By the name of the design, by the one it was pushed from, and by a link to a file whose own
    // name with the ending is a link that leads out.
    std::os::unix::fs::symlink(&secret, link("Untitled.mahito")).unwrap();
    let pull = |more: Json| json!({ "command": "pull", "params": { "overwrite": true }, "document": more });
    refused("OUTSIDE_PROJECT", &[("call", json!({ "command": "pull" })), ("call", pull(Json::Null))]);
    fusion.design().stamp = json!({ "document": "link.mahito", "content": null });
    refused("OUTSIDE_PROJECT", &[("call", pull(Json::Null))]);
    std::fs::write(link("plain.txt"), "").unwrap();
    std::os::unix::fs::symlink(link("plain.txt"), link("inner.mahito")).unwrap();
    std::os::unix::fs::symlink(&secret, link("plain.txt.mahito")).unwrap();
    refused("BAD_DOCUMENT", &[("call", pull(json!("inner"))), ("run", json!({ "code": BOX, "document": "inner" }))]);
}

// --- to Fusion and back ----------------------------------------------------------------------------

/// Answers for the add-in, with a design on Mahito's own modeller where Fusion has one. It has no
/// attributes, so the stamp is kept beside it, and calls every root component the same.
struct Fusion {
    server: Arc<Server>,
    design: Arc<Mutex<Design>>,
}

#[derive(Clone)]
struct Design {
    model: Model,
    stamp: Json,
    id: usize,
    /// How far each face is from where it should be.
    off: f64,
    /// Where the files of imports are, which this has instead of Fusion's base features. `crates/mahito-headless`
    /// tests how those are made and read.
    folder: PathBuf,
    /// Whether they were brought in there, and not by `ma push`.
    foreign: bool,
    /// What the design says their file is, if that is something else.
    says: Option<String>,
}

/// A new one, as Fusion opens it.
fn untitled(id: usize, folder: &Path) -> Design {
    let model = Model::new(Document::new("Untitled", Units::Millimetres)).unwrap();
    Design { model, stamp: Json::Null, id, off: 0.0, folder: folder.to_owned(), foreign: false, says: None }
}

impl Fusion {
    fn new(here: &Folder) -> Fusion {
        let design = Arc::new(Mutex::new(untitled(0, &here.0)));
        let slot: Arc<OnceLock<Arc<Server>>> = Arc::default();
        let wake = {
            let (slot, design) = (slot.clone(), design.clone());
            move || {
                let server = slot.wait().clone();
                if let Some((id, request)) = server.take() {
                    server.finish(id, Ok(design.lock().unwrap().answer(&request).to_string()));
                }
                Ok(())
            }
        };
        let server = Arc::new(Server::start(&here.0.join("home"), "secret", "9.9", wake).unwrap());
        let _ = slot.set(server.clone());
        Fusion { server, design }
    }

    /// What a person does to the design.
    fn change(&self, script: &str) {
        let mut design = self.design.lock().unwrap();
        let host = Arc::new(Headless::new(design.model.clone(), false));
        let options = Options { params: json!({}), ..Options::default() };
        let done = execute(&(host.clone() as Arc<dyn Host>), Job::Script(script), &options);
        assert_eq!(done["ok"], true, "{done:#}");
        design.model = host.model();
    }

    fn design(&self) -> std::sync::MutexGuard<'_, Design> {
        self.design.lock().unwrap()
    }
}

impl Design {
    fn answer(&mut self, request: &Json) -> Json {
        if request["cmd"] == "session.new" {
            *self = untitled(self.id + 1, &self.folder);
            return json!({ "document": "Untitled" });
        }
        let name = request["params"]["name"].as_str().unwrap();
        let mut params = request["params"]["params"].clone();
        let stamp = params.as_object_mut().and_then(|params| params.remove("stamp"));
        let brought = |outline: &Json| outline["timeline"].as_array().unwrap().iter().any(|f| f["type"] == "import");
        if name == "push" && brought(&params["outline"]) {
            let files = Files::new(Project::new(&self.folder, &self.folder.join("frame.mahito")));
            self.model = Model::from_outline_in(&params["outline"], files).unwrap().0;
            self.stamp = stamp.unwrap();
            return json!({ "ok": true, "result": { "features": 0, "notes": [] }, "document": "Untitled" });
        }
        if name == "pull" && brought(&self.model.outline()) {
            let mut outline = self.model.whole_outline().unwrap();
            for step in outline["timeline"].as_array_mut().unwrap().iter_mut().filter(|_| self.foreign) {
                step.as_object_mut().unwrap().retain(|key, _| !["file", "sum", "supplier"].contains(&key.as_str()));
            }
            for step in outline["timeline"].as_array_mut().unwrap().iter_mut().filter(|f| f["type"] == "import") {
                self.says.iter().for_each(|file| step["file"] = json!(file));
            }
            let design = format!("design {}", self.id);
            let result =
                json!({ "outline": outline, "design": design, "notes": [], "beyond": [], "stamp": self.stamp });
            return json!({ "ok": true, "result": result, "document": "Untitled" });
        }
        let host = Arc::new(Headless::new(self.model.clone(), false));
        let options = Options { params, ..Options::default() };
        let job = Job::Builtin(builtins::find(name).unwrap());
        let mut out = execute(&(host.clone() as Arc<dyn Host>), job, &options);
        out["document"] = json!("Untitled");
        match name {
            "push" => (self.model, self.stamp) = (host.model(), stamp.unwrap()),
            "pull" => {
                out["result"]["stamp"] = self.stamp.clone();
                out["result"]["design"] = json!(format!("design {}", self.id));
            }
            "measure" => {
                let faces = out.pointer_mut("/result/bodies/0/each_face").and_then(Json::as_array_mut);
                for face in faces.into_iter().flatten() {
                    face["centre"][0] = json!(face["centre"][0].as_f64().unwrap() + self.off);
                }
            }
            _ => {}
        }
        out
    }
}

impl Drop for Fusion {
    fn drop(&mut self) {
        self.server.stop();
    }
}

/// Part numbers and descriptions go along to Fusion and back, and count when the two are compared.
#[test]
fn part_numbers_are_the_same_there() {
    let here = Folder::new();
    let fusion = Fusion::new(&here);
    here.ma(&["new", "frame"]);
    let script = "const lid = root.occurrences.addNewComponent(adsk.core.Matrix3D.create()).component
        lid.name = 'Lid'; lid.partNumber = 'L-1'; root.description = 'All of it'";
    here.ma(&["run", "-e", script]);
    assert_eq!(here.ma(&["push"])["same"], true);
    fusion.change("root.occurrences.item(0).component.partNumber = 'L-2'; root.description = ''");
    let verified = here.ma(&["verify"]);
    let wanted = [
        "frame: its description is \"All of it\" here and \"\" in Fusion.",
        "Lid: its part number is \"L-1\" here and \"L-2\" in Fusion.",
    ];
    assert_eq!((&verified["same"], &verified["differences"]), (&json!(false), &json!(wanted)));
    here.ma(&["pull", "-d", "back"]);
    let parts = here.ma(&["inspect", "components", "-d", "back"])["components"]["items"].take();
    assert_eq!((&parts[1]["part_number"], parts[0].get("description")), (&json!("L-2"), None));
}

/// A part that was pushed comes back with the file it is from. One that was brought in there gets a file.
#[test]
fn a_pull_has_the_files_of_the_parts() {
    let here = Folder::new();
    let fusion = Fusion::new(&here);
    here.ma(&["new", "frame"]);
    here.ma(&["new", "Motor"]);
    here.ma(&["run", "-d", "Motor", "-e", BOX]);
    here.ma(&["export", "-d", "Motor", "drive.step"]);
    here.ma(&["import", "-d", "frame", "drive.step"]);
    here.ma(&["run", "-d", "frame", "-e", "root.occurrences.item(0).component.partNumber = 'M-1'"]);
    assert_eq!(here.ma(&["push", "-d", "frame"])["same"], true);

    // From a document in another folder as well.
    let files = |name: &str| {
        let doc: Json = serde_json::from_str(&text_of(&here, name)).unwrap();
        doc["timeline"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|f| f["file"].as_str().map(str::to_owned))
            .collect::<Vec<_>>()
    };
    std::fs::create_dir(here.0.join("parts")).unwrap();
    for (into, file) in [("back", "drive.step"), ("parts/back", "../drive.step")] {
        let pulled = here.ma(&["pull", "-d", into]);
        assert_eq!((&pulled["same"], pulled.get("files")), (&json!(true), None), "{pulled:#}");
        assert_eq!(files(&format!("{into}.mahito")), [file]);
        assert_eq!(here.ma(&["inspect", "components", "-d", into])["components"]["items"][1]["part_number"], "M-1");
    }
    assert!(!here.0.join(".gitignore").exists());

    std::fs::rename(here.0.join("drive.step"), here.0.join("away.step")).unwrap();
    let lost = here.fails(&["pull", "-d", "lost"]);
    assert_eq!(lost["code"], "MISSING_FILE");
    assert!(!here.0.join("lost.mahito").exists());
    std::fs::rename(here.0.join("away.step"), here.0.join("drive.step")).unwrap();

    // Another file with its name stays what it is.
    fusion.design().foreign = true;
    std::fs::write(here.0.join("Motor.step"), "mine").unwrap();
    let pulled = here.ma(&["pull", "-d", "theirs"]);
    assert_eq!(pulled["same"], true, "{pulled:#}");
    let name = json!(["Motor (2).step"]);
    assert_eq!((&pulled["files"], &pulled["kept_out_of_git"]), (&name, &name));
    assert_eq!((json!(files("theirs.mahito")), text_of(&here, "Motor.step")), (name, "mine".into()));
    assert_eq!(text_of(&here, ".gitignore"), "/Motor\\ (2).step\n");
    assert_eq!(here.ma(&["inspect", "bodies", "-d", "theirs"])["bodies"]["count"], 1);
    // The next pull finds it.
    let again = here.ma(&["pull", "-d", "theirs"]);
    assert_eq!((again.get("files"), again.get("kept_out_of_git"), &again["same"]), (None, None, &json!(true)));
}

/// The file of a suppressed part is not read, so what the design says of it was never looked at.
#[test]
fn a_design_names_no_file_outside_the_project() {
    let (here, there) = (Folder::new(), Folder::new());
    let fusion = Fusion::new(&here);
    here.ma(&["new", "frame"]);
    make_box(&here);
    here.ma(&["export", "box.step"]);
    let step = std::fs::read_to_string(here.0.join("box.step")).unwrap();
    std::fs::write(here.0.join("part.step"), by("McMaster-Carr", &step)).unwrap();
    here.ma(&["import", "part.step"]);
    here.ma(&["push"]);
    fusion.change("design.timeline.item(design.timeline.count - 1).isSuppressed = true");
    let up = format!("../{}/x.step", there.0.file_name().unwrap().to_str().unwrap());
    for file in [there.0.join("x.step").to_str().unwrap().to_owned(), up] {
        fusion.design().says = Some(file.clone());
        assert_eq!(here.fails(&["pull", "-d", "back"])["code"], "OUTSIDE_PROJECT", "{file}");
        assert!(!there.0.join(".gitignore").exists() && !here.0.join("back.mahito").exists(), "{file}");
    }
    // What is no name of a file.
    for file in ["..", "", "parts/.."] {
        fusion.design().says = Some(file.into());
        assert_eq!(here.fails(&["pull", "-d", "back"])["code"], "BAD_OUTLINE", "{file:?}");
        assert!(!here.0.join("back.mahito").exists());
    }
    fusion.design().says = None;
    assert_eq!(here.ma(&["pull", "-d", "back"])["same"], true);
}

/// A hole that skips a body comes back as one, and the body it skips under its name.
#[test]
fn a_hole_skips_the_same_bodies_after_a_push_and_a_pull() {
    let here = Folder::new();
    let _fusion = Fusion::new(&here);
    here.ma(&["new", "part"]);
    let script = "
const F = adsk.fusion, NEW = F.FeatureOperations.NewBodyFeatureOperation
const plate = (plane, name) => { const s = root.sketches.add(plane); s.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(4, 4, 0))
  const made = root.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), NEW).bodies.item(0); made.name = name; return made }
plate(root.xYConstructionPlane, 'low')
const level = root.constructionPlanes.createInput(); level.setByOffset(root.xYConstructionPlane, value(1))
const high = plate(root.constructionPlanes.add(level), 'high')
// Not on the face, where a sketch needs a newer format by itself.
const top = root.constructionPlanes.createInput(); top.setByOffset(root.xYConstructionPlane, value(2))
const s = root.sketches.add(root.constructionPlanes.add(top)), holes = root.features.holeFeatures
const input = holes.createSimpleInput(value('10 mm')); input.setPositionBySketchPoint(s.sketchPoints.add(s.modelToSketchSpace(point(2, 2, 2))))
input.setAllExtent(F.ExtentDirections.PositiveExtentDirection); input.participantBodies = [high]; holes.add(input)";
    here.ma(&["run", "-e", script]);
    assert_eq!(here.ma(&["push"])["same"], true);
    here.ma(&["new", "back"]);
    let pulled = here.ma(&["pull", "-d", "back"]);
    assert_eq!((&pulled["same"], &pulled["notes"]), (&json!(true), &json!([])), "{pulled:#}");
    let document: Json = serde_json::from_str(&text_of(&here, "back.mahito")).unwrap();
    let hole = document["timeline"].as_array().unwrap().iter().find(|f| f["type"] == "hole").unwrap();
    assert_eq!((&document["mahito"], hole["bodies"].as_array().map(Vec::len)), (&json!(3), Some(1)), "{hole:#}");
}

const THICKER: &str = "root.features.extrudeFeatures.item(0).extentOne.distance.expression = '30 mm'";
const RENAME: &str = "root.bRepBodies.item(0).name = 'block'";

fn text_of(here: &Folder, name: &str) -> String {
    std::fs::read_to_string(here.0.join(name)).unwrap()
}

#[test]
fn a_pull_does_not_take_changes_away() {
    let here = Folder::new();
    let fusion = Fusion::new(&here);
    here.ma(&["new", "part"]);
    make_box(&here);
    let pushed = here.ma(&["push"]);
    assert_eq!((&pushed["same"], &pushed["bodies"]), (&json!(true), &json!(1)), "{pushed:#}");

    // Only Fusion's side changed: it comes back, as often as one asks.
    fusion.change(RENAME);
    for _ in 0..2 {
        let pulled = here.ma(&["pull"]);
        assert_eq!((&pulled["document"], &pulled["same"]), (&json!("part.mahito"), &json!(true)));
        assert_eq!(here.ma(&["measure"])["bodies"][0]["body"], "block");
    }
    // Taken back it is what was pushed, which the design has too.
    here.ma(&["undo"]);
    here.ma(&["pull"]);

    // Changed here, whether or not it was there as well, and named or not.
    here.ma(&["run", "-e", THICKER]);
    let mine = text_of(&here, "part.mahito");
    for args in [&["pull"][..], &["pull", "-d", "part"], &["pull", "--force"]] {
        let stopped = here.fails(args);
        assert_eq!(stopped["code"], "WOULD_OVERWRITE", "{stopped:#}");
        assert_eq!(stopped["details"]["changes"][0]["what"], THICKER[..60]);
        assert!(stopped["hint"].as_str().unwrap().contains("--overwrite"));
        assert_eq!(text_of(&here, "part.mahito"), mine);
    }
    // Not even without the folder that remembers: the design knows what was pushed.
    std::fs::remove_dir_all(here.0.join(".mahito")).unwrap();
    assert_eq!(here.fails(&["pull"])["code"], "WOULD_OVERWRITE");
    assert_eq!(here.ma(&["pull", "-d", "beside"])["same"], true);
    here.ma(&["pull", "--overwrite", "-d", "part"]);
    assert_eq!(here.ma(&["undo", "-d", "part"])["steps"], 1);
    assert_eq!(text_of(&here, "part.mahito"), mine);
}

/// A pull numbers the features anew, so nothing can be told by its number then.
#[test]
fn a_diff_goes_by_names_after_a_pull() {
    let here = Folder::new();
    let fusion = Fusion::new(&here);
    here.ma(&["new", "part"]);
    let script = format!("root.sketches.add(root.xYConstructionPlane).name = 'spare'\n{BOX}");
    here.ma(&["run", "-e", &script]);
    here.ma(&["run", "-e", "root.sketches.itemByName('spare').deleteMe()"]);
    here.ma(&["push"]);
    fusion.change(&format!("{THICKER}; {RENAME}"));
    here.ma(&["pull"]);
    let diff = here.ma(&["diff"]);
    let changed = json!([{ "name": "Extrude1", "type": "Extrude", "set": { "d1": "10 mm -> 30 mm" } }]);
    assert_eq!(diff["features"], json!({ "same": 0, "changed": changed }), "{diff:#}");
    assert_eq!((&diff["sketches"], diff["note"].is_string()), (&json!({ "same": 1 }), true));
    assert_eq!(diff["bodies"]["same"], 0);
}

/// Holes so small that they hardly count in what a whole body measures.
#[test]
fn a_small_hole_of_another_size_is_found() {
    let here = Folder::new();
    let fusion = Fusion::new(&here);
    for (i, (thick, was, is)) in [(0.1, 0.1, 0.2), (0.2, 0.2, 0.25), (1.0, 0.2, 0.215)].into_iter().enumerate() {
        let name = format!("plate{i}");
        here.ma(&["new", &name]);
        let script = format!(
            "const s = root.sketches.add(root.xYConstructionPlane), C = s.sketchCurves
            C.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(1, 1, 0))
            const c = C.sketchCircles.addByCenterRadius(point(0.5, 0.5, 0), mm({was}) / 2)
            s.sketchDimensions.addDiameterDimension(c, point(0.6, 0.6, 0))
            const p = s.profiles.toArray().sort((a, b) => b.areaProperties().area - a.areaProperties().area)[0]
            root.features.extrudeFeatures.addSimple(p, value('{thick} mm'), 0)"
        );
        here.ma(&["run", "-d", &name, "-e", &script]);
        assert_eq!(here.ma(&["push", "-d", &name])["same"], true);
        let resize = "root.sketches.item(0).sketchDimensions.item(0).parameter.expression =";
        fusion.change(&format!("{resize} '{is} mm'"));
        let verified = here.ma(&["verify", "-d", &name]);
        assert_eq!(verified["same"], false, "{was} to {is} mm");
        let line = verified["differences"][0].as_str().unwrap();
        assert!(line.starts_with("Body1: only here it has a Cylinder face"), "{line}");
    }
}

/// Every kind of surface, and parts inside parts.
#[test]
fn one_of_everything_is_the_same_there() {
    let here = Folder::new();
    let fusion = Fusion::new(&here);
    here.ma(&["new", "all"]);
    here.ma(&["run", "-e", include_str!("../../../parity/everything.js")]);
    let pushed = here.ma(&["push"]);
    assert_eq!(pushed["same"], true, "{pushed:#}");
    // No shape shows how long a thread is.
    fusion.change("root.features.threadFeatures.item(0).threadLength.expression = '15 mm'");
    let line = &here.ma(&["verify"])["differences"];
    assert_eq!(line, &json!(["Thread1: its length is 2 here and 1.5 in Fusion."]));
}

#[test]
fn a_material_is_seen_everywhere() {
    let here = Folder::new();
    let fusion = Fusion::new(&here);
    here.ma(&["new", "box"]);
    make_box(&here);
    let was = text_of(&here, "box.mahito");
    let to = |name: &str| {
        format!("root.material = app.materialLibraries.itemByName('Mahito').materials.itemByName('{name}')")
    };
    let done = here.ma(&["run", "-e", &to("PLA")]);
    let changed = json!({ "materials": { "PLA": "added, 1240 kg/m³" }, "made_of": { "Body1": "Steel -> PLA" } });
    assert!(done["step"].is_number());
    assert_eq!(done["changed"], changed);
    let back = json!({ "materials": { "PLA": "removed" }, "made_of": { "Body1": "PLA -> Steel" } });
    assert_eq!(here.ma(&["undo"])["changed"], back);
    assert_eq!(here.ma(&["redo"])["changed"], changed);
    let of = |json: &Json| (json["material"].clone(), json["mass_kg"].as_f64().map(|m| (m * 1e9).round() / 1e9));
    let (steel, plastic) = ((json!("Steel"), Some(0.0628)), (json!("PLA"), Some(0.00992)));
    assert_eq!(of(&here.ma(&["inspect", "bodies"])["bodies"]["items"][0]), plastic);
    let there_is = here.ma(&["inspect", "materials"])["materials"].take();
    assert_eq!(there_is["items"][1], json!({ "name": "PLA", "kg_per_m3": 1240, "bodies": 1, "mass_kg": 0.00992 }));
    let few = here.ma(&["inspect", "materials", "--limit", "1"])["materials"].take();
    assert_eq!((few["items"].as_array().unwrap().len(), &few["library"]["kg_per_m3"]), (1, &json!({ "Steel": 7850 })));
    assert!((here.ma(&["measure"])["bodies"][0]["mass"].as_f64().unwrap() - 0.00992).abs() < 1e-12);

    let diff = here.ma(&["diff"]);
    let changed = &diff["bodies"]["changed"][0];
    assert_eq!((&diff["same"], of(&changed["before"]), of(&changed["after"])), (&json!(false), steel, plastic));
    assert!(changed.get("added").is_none() && changed.get("removed").is_none(), "its shape is the same: {diff:#}");
    let told = json!({ "same": 1, "added": { "PLA": "1240 kg/m³" }, "new_bodies_in": { "box": "Steel -> PLA" } });
    assert_eq!(diff["materials"], told);

    assert_eq!(here.ma(&["push"])["same"], true);
    fusion.change(&to("Oak"));
    let line = &here.ma(&["verify"])["differences"];
    assert_eq!(line, &json!(["Body1: it is made of PLA of 1240 kg/m³ here and of Oak of 640 kg/m³ in Fusion."]));
    let heavier = "root.material.materialProperties.itemById('structural_Density').value";
    fusion.change(&format!("{}; {heavier} = 1240.002", to("PLA")));
    let line = &here.ma(&["verify"])["differences"];
    assert_eq!(line, &json!(["Body1: it is made of PLA of 1240 kg/m³ here and of PLA of 1240.002 kg/m³ in Fusion."]));
    // Closer to each other than `verify` tells apart.
    here.ma(&["run", "-e", &format!("{heavier} = 1240.0000001")]);
    assert_eq!(here.ma(&["diff"])["materials"], Json::Null);
    here.ma(&["push"]);
    fusion.change(&to("Oak"));
    assert_eq!(here.ma(&["pull"])["same"], true);
    assert_eq!(of(&here.ma(&["inspect", "bodies"])["bodies"]["items"][0]), (json!("Oak"), Some(0.00512)));

    // One where nothing was said is as it always was.
    let format = |text: &str| serde_json::from_str::<Json>(text).unwrap()["mahito"].take();
    here.ma(&["run", "-e", &to("Steel")]);
    assert_eq!((format(&was), format(&text_of(&here, "box.mahito"))), (json!(3), json!(5)));
    here.ma(&["run", "-e", "for (const m of ['Oak', 'PLA']) design.materials.itemByName(m).deleteMe()"]);
    assert_eq!(format(&text_of(&here, "box.mahito")), 3);
}

#[test]
fn a_push_tells_which_materials_it_leaves_out() {
    let here = Folder::new();
    let _fusion = Fusion::new(&here);
    here.ma(&["new", "boxes"]);
    for _ in 0..2 {
        here.ma(&["run", "-e", &BOX.replace("value(1), 0)", "value(1), 3)")]);
    }
    let script = "root.material = app.materialLibraries.itemByName('Mahito').materials.itemByName('PLA')
        design.timeline.item(1).isSuppressed = true";
    here.ma(&["run", "-e", script]);
    let name = "Body1: it is suppressed, and that it is made of PLA was left out";
    assert_eq!(here.ma(&["push"])["notes"], json!([name]));
}

/// It says what is known of how the document came to be what it is.
#[test]
fn a_stopped_pull_says_what_changed() {
    let here = Folder::new();
    let fusion = Fusion::new(&here);
    let pushed = |name: &str| {
        here.ma(&["new", name]);
        here.ma(&["run", "-d", name, "-e", BOX]);
        here.ma(&["run", "-d", name, "-e", "design.userParameters.add('a', value(1), 'mm', '')"]);
        here.ma(&["push", "-d", name]);
    };
    let stopped = |name: &str| {
        let stopped = here.fails(&["pull"]);
        assert_eq!(stopped["code"], "WOULD_OVERWRITE", "{name}: {stopped:#}");
        (stopped["message"].as_str().unwrap().to_owned(), stopped["details"].clone())
    };
    // What was pulled is gone from the history, and what was pushed is not.
    pushed("one");
    fusion.change(RENAME);
    here.ma(&["pull"]);
    here.ma(&["undo", "-d", "one"]);
    here.ma(&["run", "-d", "one", "-e", THICKER]);
    let (says, details) = stopped("one");
    assert_eq!(details["changes"].as_array().unwrap().len(), 1, "{says} {details:#}");

    pushed("two");
    here.ma(&["undo", "-d", "two"]);
    let (says, details) = stopped("two");
    assert!(says.contains("last pushed or pulled. The last step was taken back.") && details.is_null(), "{says}");
    here.ma(&["run", "-d", "two", "-e", THICKER]);
    let (says, details) = stopped("two");
    assert!(says.contains("no longer in its history") && details.is_null(), "{says}");
    std::fs::remove_dir_all(here.0.join(".mahito")).unwrap();
    let (says, _) = stopped("two");
    assert!(says.contains("not what was pushed to this design") && !says.contains("changed since"), "{says}");
}

#[test]
fn a_pull_that_is_not_the_same_replaces_nothing() {
    let here = Folder::new();
    let fusion = Fusion::new(&here);
    here.ma(&["new", "part"]);
    make_box(&here);
    here.ma(&["push"]);
    fusion.change(RENAME);
    fusion.design().off = 0.5;
    let was = text_of(&here, "part.mahito");
    let stopped = here.fails(&["pull"]);
    assert_eq!(stopped["code"], "WOULD_OVERWRITE");
    let differences = stopped["details"]["differences"].as_array().unwrap();
    assert!(differences[0].as_str().unwrap().starts_with("block: only here it has a Plane face"), "{differences:?}");
    assert_eq!(text_of(&here, "part.mahito"), was);
    let beside = here.ma(&["pull", "-d", "new one"]);
    assert_eq!((&beside["same"], &beside["features"]), (&json!(false), &json!(2)));
    assert_eq!(here.ma(&["pull", "-d", "part", "--overwrite"])["same"], false);
}

/// Naming a document is no consent to lose what is only in it.
#[test]
fn a_pull_of_another_design_stops_too() {
    let here = Folder::new();
    let fusion = Fusion::new(&here);
    fusion.change(BOX);
    assert_eq!(here.ma(&["pull"])["document"], "Untitled.mahito");
    fusion.change(RENAME);
    here.ma(&["pull"]); // all of the first is in Fusion
    here.ma(&["run", "-e", THICKER]);
    for args in [&["pull"][..], &["pull", "-d", "Untitled"]] {
        let stopped = here.fails(args);
        assert_eq!(
            (&stopped["code"], &stopped["details"]["changes"][0]["step"]),
            (&json!("WOULD_OVERWRITE"), &json!(3))
        );
        assert!(stopped["hint"].as_str().unwrap().contains("--overwrite"));
    }

    // One with nothing in it, whatever comes; then one that never was in Fusion.
    fusion.design().off = 0.5;
    here.ma(&["new", "other"]);
    assert_eq!(here.ma(&["pull", "-d", "other"])["same"], false);
    fusion.design().off = 0.0;
    here.ma(&["new", "mine"]);
    here.ma(&["run", "-d", "mine", "-e", BOX, "--param", "width=6"]);
    let stopped = here.fails(&["pull", "-d", "mine"]);
    assert!(stopped["message"].as_str().unwrap().contains("no record that it was ever"), "{stopped:#}");

    // Pushed, but the design in front is of another document.
    here.ma(&["push", "-d", "mine"]);
    here.ma(&["push", "-d", "other"]);
    here.ma(&["pull", "-d", "mine"]);
    here.ma(&["run", "-d", "mine", "-e", THICKER]);
    assert_eq!(here.fails(&["pull", "-d", "mine"])["code"], "WOULD_OVERWRITE");

    // One that an older `ma` pushed does not say what it was.
    here.ma(&["new", "old"]);
    here.ma(&["run", "-d", "old", "-e", BOX, "--param", "width=6"]);
    fusion.design().stamp = json!({ "document": "old.mahito", "content": null });
    let pulled = here.ma(&["pull"]);
    assert_eq!(pulled["document"], "old.mahito");
    assert!(pulled["notes"][0].as_str().unwrap().contains("older ma"), "{pulled:#}");
    assert_eq!(here.ma(&["pull"])["notes"], json!([]));
}

/// Every new design in Fusion has the same name.
#[test]
fn a_design_that_was_never_pulled_replaces_nothing_by_its_name() {
    let here = Folder::new();
    let fusion = Fusion::new(&here);
    fusion.change(BOX);
    here.ma(&["pull"]);
    fusion.change(RENAME);
    assert_eq!(here.ma(&["pull"])["same"], true);

    // Another one. What there is came from Fusion, but that design may be gone by now.
    *fusion.design() = untitled(1, &here.0);
    fusion.change(BOX);
    let was = text_of(&here, "Untitled.mahito");
    let stopped = here.fails(&["pull"]);
    assert_eq!(stopped["code"], "WOULD_OVERWRITE");
    assert_eq!(stopped["message"], "Untitled.mahito is there already, and not known to be this design.");
    let hint = stopped["hint"].as_str().unwrap();
    assert!(hint.contains("--document") && hint.contains("--overwrite"), "{hint}");
    assert_eq!(text_of(&here, "Untitled.mahito"), was);

    // Named, it is known from then on, and the first design is not.
    here.ma(&["pull", "-d", "Untitled"]);
    fusion.change(RENAME);
    here.ma(&["pull"]);
    fusion.design().id = 0;
    fusion.change("root.bRepBodies.item(0).name = 'first'");
    assert_eq!(here.fails(&["pull"])["code"], "WOULD_OVERWRITE");
    here.ma(&["pull", "--overwrite"]);
    fusion.change("root.bRepBodies.item(0).name = 'last'");
    here.ma(&["pull"]);
}

/// What `ma undo` may not bring back is not replaced, whatever was said.
#[test]
fn a_pull_replaces_only_documents() {
    let here = Folder::new();
    let fusion = Fusion::new(&here);
    fusion.change(BOX);
    std::fs::write(here.0.join("photo.mahito"), b"\xff\xd8\xff").unwrap();
    std::fs::write(here.0.join("notes.mahito"), "not a document").unwrap();
    for (name, code) in [("photo", "FILE_ERROR"), ("notes", "BAD_DOCUMENT")] {
        let was = std::fs::read(here.0.join(name).with_extension("mahito")).unwrap();
        for args in [&["pull", "-d", name][..], &["pull", "--overwrite", "-d", name]] {
            assert_eq!(here.fails(args)["code"], code);
        }
        assert_eq!(std::fs::read(here.0.join(name).with_extension("mahito")).unwrap(), was);
    }
}

/// The design knows the document by the name it had.
#[test]
fn a_document_with_another_name_keeps_its_changes() {
    let here = Folder::new();
    let _fusion = Fusion::new(&here);
    here.ma(&["new", "part"]);
    make_box(&here);
    here.ma(&["push"]);
    std::fs::rename(here.0.join("part.mahito"), here.0.join("lid.mahito")).unwrap();
    here.ma(&["pull", "-d", "lid"]); // nothing is lost: it is what was pushed
    here.ma(&["run", "-e", THICKER]);
    assert_eq!(here.fails(&["pull", "-d", "lid"])["code"], "WOULD_OVERWRITE");
    let made = here.ma(&["pull"]);
    assert_eq!(made["document"], "Untitled.mahito");
    assert_eq!(made["notes"], json!(["The design was pushed from part.mahito, which is not in this folder."]));
}

#[cfg(unix)]
#[test]
fn a_document_that_is_a_link_keeps_its_changes() {
    let here = Folder::new();
    let fusion = Fusion::new(&here);
    here.ma(&["new", "shared/real"]);
    std::os::unix::fs::symlink(here.0.join("shared/real.mahito"), here.0.join("part.mahito")).unwrap();
    make_box(&here);
    here.ma(&["push"]);
    for name in ["a", "b"] {
        fusion.change(&format!("root.bRepBodies.item(0).name = '{name}'"));
        assert_eq!(here.ma(&["pull"])["document"], "part.mahito");
    }
    here.ma(&["run", "-e", THICKER]);
    assert_eq!(here.fails(&["pull"])["details"]["changes"].as_array().unwrap().len(), 1);

    // One that leads out is neither lost nor written to, until the person names it.
    let there = Folder::new();
    there.ma(&["new", "real"]);
    std::fs::remove_file(here.0.join("part.mahito")).unwrap();
    std::os::unix::fs::symlink(there.0.join("real.mahito"), here.0.join("part.mahito")).unwrap();
    let (was, stopped) = (text_of(&there, "real.mahito"), here.fails(&["pull", "--overwrite"]));
    assert_eq!(stopped["code"], "OUTSIDE_PROJECT");
    assert!(stopped["hint"].as_str().unwrap().contains("a link that leads out"), "{stopped:#}");
    assert!(!here.0.join("Untitled.mahito").exists());
    assert_eq!(text_of(&there, "real.mahito"), was);
    here.ma(&["pull", "-d", "part"]);
    assert_ne!(text_of(&there, "real.mahito"), was);
}

/// The only document there is was not named by that.
#[test]
fn a_pull_over_mcp_has_to_be_named_too() {
    let here = Folder::new();
    let fusion = Fusion::new(&here);
    fusion.change(BOX);
    here.ma(&["new", "part"]);
    here.ma(&["run", "-e", BOX, "--param", "width=6"]);
    let was = text_of(&here, "part.mahito");
    let ask = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "call", "arguments": { "command": "pull" } } });
    let mut server = here.command().arg("mcp").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    server.stdin.take().unwrap().write_all(format!("{ask}\n").as_bytes()).unwrap();
    let out = String::from_utf8(server.wait_with_output().unwrap().stdout).unwrap();
    assert!(out.contains("Untitled.mahito"), "{out}");
    assert_eq!(text_of(&here, "part.mahito"), was);
}

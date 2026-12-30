"""The script engine against the fake Fusion: the mirror, the errors, and confinement."""

import os
import tempfile
import unittest

from harness import adsk, run

BOX = """
const sketch = root.sketches.add(root.xYConstructionPlane)
sketch.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(mm(40), mm(30), 0))
const extrudes = root.features.extrudeFeatures
const input = extrudes.createInput(sketch.profiles.item(0), adsk.fusion.FeatureOperations.NewBodyFeatureOperation)
input.setDistanceExtent(false, value(2))
const feature = extrudes.add(input)
"""


def ok(source, **options):
    outcome, app = run(source, **options)
    assert outcome["ok"], outcome.get("error")
    return outcome["result"], outcome, app


def fail(source, **options):
    outcome, app = run(source, **options)
    assert not outcome["ok"], outcome.get("result")
    return outcome["error"], outcome, app


class Mirror(unittest.TestCase):
    def test_a_script_models_and_returns_plain_data(self):
        result, outcome, app = ok(BOX + "console.log('made', feature.name)\nreturn { body: feature.bodies.item(0), volume: feature.bodies.item(0).volume }")
        self.assertEqual(result["body"], {"$type": "adsk.fusion.BRepBody", "name": "Body1"})
        self.assertAlmostEqual(result["volume"], 24.0)
        self.assertEqual(outcome["logs"], ["made Extrude1"])
        self.assertEqual(app.activeProduct.rootComponent.bRepBodies.count, 1)

    def test_collections_work_as_javascript_expects(self):
        result, _, _ = ok(BOX + """
        const bodies = root.bRepBodies
        const names = []
        for (const body of bodies) names.push(body.name)
        return { names, length: bodies.length, first: bodies[0].name, byName: bodies["Body1"].volume,
                 mapped: bodies.map(b => b.name), missing: bodies.item(5) }
        """)
        self.assertEqual(result, {"names": ["Body1"], "length": 1, "first": "Body1", "byName": 24.0,
                                  "mapped": ["Body1"], "missing": None})

    def test_arguments_can_be_given_by_name(self):
        result, _, _ = ok("return root.sketches.add(root.xYConstructionPlane, { occurrenceForCreation: null }).name")
        self.assertEqual(result, "Sketch1")

    def test_the_same_entity_twice_is_equal_but_not_identical(self):
        result, _, _ = ok(BOX + "const a = root.bRepBodies.item(0), b = root.bRepBodies.item(0)\nreturn [a === b, a.equals(b), a.equals(root)]")
        self.assertEqual(result, [False, True, False])

    def test_parameters_and_helpers(self):
        result, _, _ = ok("return [ma.params.width, mm(25), inches(1), Math.round(deg(180) * 1000)]", params={"width": 40})
        self.assertEqual(result, [40, 2.5, 2.54, 3142])

    def test_results_are_converted_to_json(self):
        result, _, _ = ok("const m = new Map([['a', 1]]); const s = new Set([1, 2]); return { m, s, d: undefined, n: null, nested: [{ root }] }")
        self.assertEqual(result["m"], {"a": 1})
        self.assertEqual(result["s"], [1, 2])
        self.assertEqual(result["nested"][0]["root"]["$type"], "adsk.fusion.Component")

    def test_await_on_a_fusion_object_is_harmless(self):
        result, _, _ = ok("const r = await root; return r.name")
        self.assertEqual(result, "Untitled")


class Errors(unittest.TestCase):
    def test_a_mistyped_member_is_refused_with_a_suggestion(self):
        error, outcome, _ = fail("return root.sketchs.count")
        self.assertEqual(error["code"], "NO_MEMBER")
        self.assertIn("Did you mean 'sketches'", error["message"])
        self.assertEqual(error["line"], 1)
        self.assertEqual(outcome["first_error"]["member"], "adsk.fusion.Component.sketchs")

    def test_a_related_name_is_suggested_when_no_spelling_is_near(self):
        error, _, _ = fail("return root.bodys")
        self.assertIn("'bRepBodies'", error["message"])

    def test_wrong_argument_types_name_the_parameters(self):
        error, _, _ = fail("root.sketches.add('not a plane')")
        self.assertEqual(error["code"], "TYPE_ERROR")
        self.assertIn("planarEntity", error["hint"])

    def test_fusion_refusing_an_operation_is_a_fusion_error(self):
        error, _, _ = fail("const s = root.sketches.add(root.xYConstructionPlane)\ns.sketchCurves.sketchLines.addTwoPointRectangle(point(0,0,0), point(0,0,0))")
        self.assertEqual(error["code"], "FUSION_ERROR")
        self.assertEqual(error["line"], 2)

    def test_a_caught_error_is_still_reported(self):
        result, outcome, _ = ok("try { root.sketches.add(5) } catch (e) { return e.code }")
        self.assertEqual(result, "TYPE_ERROR")
        self.assertEqual(outcome["first_error"]["code"], "TYPE_ERROR")

    def test_a_syntax_error_points_at_the_scripts_own_line(self):
        error, _, _ = fail("const a = 1;\nconst b = a +* 2;\nreturn b")
        self.assertEqual((error["code"], error["line"]), ("SYNTAX_ERROR", 2))
        self.assertIn(">    2 | const b = a +* 2;", error["message"])
        error, _, _ = fail("return (1 +")
        self.assertIn("ends before", error["message"])

    def test_a_runaway_script_is_stopped(self):
        error, _, _ = fail("while (true) {}", limits={"timeout_ms": 200})
        self.assertEqual(error["code"], "LIMIT")
        error, _, _ = fail(BOX + "for (let i = 0; i < 1000; i++) root.bRepBodies.item(0)", limits={"max_objects": 50})
        self.assertFalse("result" in error)

    def test_read_only_properties_and_namespaces(self):
        error, _, _ = fail("root.bRepBodies.count = 3")
        self.assertEqual(error["code"], "READ_ONLY")
        error, _, _ = fail("adsk.core.Point3D = 1")
        self.assertEqual(error["code"], "READ_ONLY")

    def test_module_level_functions_are_out_of_reach(self):
        error, _, _ = fail("return adsk.core.Application_get()")
        self.assertIn(error["code"], ("NO_MEMBER", "SCRIPT_ERROR"))


class Capabilities(unittest.TestCase):
    DENIED = {
        "ui": "ui.messageBox('hi')",
        "text-commands": "app.executeTextCommand('Document.Info')",
        "prefs": "app.preferences.generalPreferences.userLanguage = 3",
        "net": "adsk.core.HttpRequest.create('https://example.com', 0)",
        "cloud": "doc.save('v2')",
        "events": "app.documentOpened",
    }

    def test_each_capability_is_closed_by_default(self):
        for capability, source in self.DENIED.items():
            with self.subTest(capability):
                error, _, app = fail(source)
                self.assertEqual((error["code"], error["capability"]), ("DENIED", capability))
                self.assertIn(f"--allow {capability}", error["message"])
                self.assertEqual(app.userInterface._boxes, [])
                self.assertEqual(app._text_commands, [])

    def test_the_operator_can_open_one(self):
        for capability, source in self.DENIED.items():
            if capability == "events":
                continue  # an event still has no handler a script could give it
            with self.subTest(capability):
                outcome, _ = run(source, allow=[capability])
                self.assertTrue(outcome["ok"], outcome.get("error"))

    def test_one_capability_does_not_open_another(self):
        error, _, _ = fail("ui.messageBox('hi')", allow=["cloud", "fs"])
        self.assertEqual(error["capability"], "ui")

    def test_cloud_data_can_be_read_not_changed(self):
        result, _, _ = ok("return doc.dataFile.name")
        self.assertEqual(result, "Untitled")
        for source in ("doc.dataFile.deleteMe()", "doc.dataFile.name = 'x'", "doc.close(false)"):
            error, _, _ = fail(source)
            self.assertEqual(error["capability"], "cloud", source)

    def test_an_unknown_capability_is_the_add_ins_mistake(self):
        with self.assertRaises(ValueError):
            run("return 1", allow=["everything"])


class Paths(unittest.TestCase):
    EXPORT = "const o = design.exportManager.createSTEPExportOptions(%r); design.exportManager.execute(o); return o.filename"

    def setUp(self):
        self.project = os.path.realpath(tempfile.mkdtemp(prefix="mahito-paths-"))

    def test_a_relative_path_lands_in_the_project_and_its_folder_is_made(self):
        result, _, _ = ok(self.EXPORT % "out/deep/part.step", project=self.project)
        self.assertEqual(result, os.path.join(self.project, "out", "deep", "part.step"))
        self.assertTrue(os.path.exists(result))

    def test_paths_that_leave_the_project_are_refused(self):
        for path in ("/tmp/part.step", "../part.step", "out/../../part.step", "~/part.step"):
            with self.subTest(path):
                error, _, _ = fail(self.EXPORT % path, project=self.project)
                self.assertEqual((error["code"], error["capability"]), ("OUTSIDE_PROJECT", "fs"))

    def test_a_link_out_of_the_project_is_followed_and_refused(self):
        outside = os.path.realpath(tempfile.mkdtemp(prefix="mahito-outside-"))
        os.symlink(outside, os.path.join(self.project, "escape"))
        error, _, _ = fail(self.EXPORT % "escape/part.step", project=self.project)
        self.assertEqual(error["code"], "OUTSIDE_PROJECT")
        self.assertEqual(os.listdir(outside), [])

    def test_without_a_project_no_path_is_accepted(self):
        error, _, _ = fail(self.EXPORT % "part.step")
        self.assertEqual(error["code"], "OUTSIDE_PROJECT")

    def test_property_assignments_are_checked_too(self):
        error, _, _ = fail("const o = design.exportManager.createSTEPExportOptions('a.step'); o.filename = '/tmp/b.step'", project=self.project)
        self.assertEqual(error["code"], "OUTSIDE_PROJECT")

    def test_text_that_reads_as_a_path_is_refused_anywhere(self):
        error, _, _ = fail(BOX + "root.bRepBodies.item(0).name = '/etc/passwd'", project=self.project)
        self.assertEqual(error["code"], "OUTSIDE_PROJECT")
        result, _, _ = ok(BOX + "const b = root.bRepBodies.item(0); b.name = 'a/b, 1/2'; return b.name", project=self.project)
        self.assertEqual(result, "a/b, 1/2")

    def test_fs_lifts_the_project_folder(self):
        target = os.path.join(os.path.realpath(tempfile.mkdtemp(prefix="mahito-fs-")), "part.step")
        result, _, _ = ok(self.EXPORT % target, project=self.project, allow=["fs"])
        self.assertEqual(result, target)
        self.assertTrue(os.path.exists(target))


class Commands(unittest.TestCase):
    def test_a_script_runs_mahitos_commands_through_the_add_in(self):
        seen = []

        def command(name, params):
            seen.append((name, params))
            return {"counts": {"bodies": 2}, "items": [1, 2.5, "x", None, True]}

        outcome, _ = run("return [ma.inspect({ what: ['summary'] }).counts.bodies, ma.session === undefined, ma.inspect('bodies').items]",
                         command=command, commands=["inspect"])
        self.assertTrue(outcome["ok"], outcome.get("error"))
        self.assertEqual(outcome["result"], [2, True, [1, 2.5, "x", None, True]])
        self.assertEqual(seen, [("inspect", {"what": ["summary"]}), ("inspect", "bodies")])

    def test_only_the_commands_it_was_given(self):
        outcome, _ = run("return ma.export({ out: 'x.step' })", command=lambda name, params: 1, commands=["inspect"])
        self.assertFalse(outcome["ok"])

    def test_a_command_that_fails_fails_the_script(self):
        def command(name, params):
            raise RuntimeError("no such section")

        outcome, _ = run("return ma.inspect({})", command=command, commands=["inspect"])
        self.assertFalse(outcome["ok"])
        self.assertIn("no such section", outcome["error"]["message"])


if __name__ == "__main__":
    unittest.main()

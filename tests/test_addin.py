"""The real add-in on the fake Fusion, driven over its real socket: no Fusion needed."""

import base64
import json
import os
import stat
import threading
import time
import unittest

import client
from harness import Addin

BOX = """
const sketch = root.sketches.add(root.xYConstructionPlane)
sketch.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(4, 3, 0))
const extrudes = root.features.extrudeFeatures
const input = extrudes.createInput(sketch.profiles.item(0), adsk.fusion.FeatureOperations.NewBodyFeatureOperation)
input.setDistanceExtent(false, value(2))
const feature = extrudes.add(input)
return { volume: feature.bodies.item(0).volume }
"""


class AddinCase(unittest.TestCase):
    config = None

    def setUp(self):
        self.addin = Addin(self.config)
        self.addCleanup(self.addin.stop)

    def bodies(self):
        return self.addin.design.rootComponent.bRepBodies.count


class Running(AddinCase):
    def test_status_shows_fusion_documents_and_sessions(self):
        status = self.addin.ok("status")
        self.assertTrue(status["responsive"])
        self.assertEqual(status["fusion"], "2707.1.38-fake")
        self.assertEqual([d["name"] for d in status["documents"]], ["Untitled"])
        self.assertEqual(status["sessions"][0]["name"], "default")
        self.assertIn("libraries", status["capabilities"]["available"])

    def test_status_answers_with_no_document_open(self):
        self.addin.app.activeDocument.close(False)
        status = self.addin.ok("status")
        self.assertEqual((status["documents"], status["workspace"]), ([], None))
        self.assertEqual(self.addin.error("inspect")["code"], "NO_DOCUMENT")
        self.addin.ok("session.new", {"name": "fresh"})
        self.assertEqual(self.addin.ok("status")["workspace"], "Design")

    def test_the_endpoint_file_is_private_and_removed_on_stop(self):
        path = os.path.join(self.addin.home, "endpoint.json")
        self.assertEqual(stat.S_IMODE(os.stat(path).st_mode), 0o600)
        self.addin.host.stop()
        self.assertFalse(os.path.exists(path))

    def test_a_wrong_token_or_protocol_is_refused(self):
        where = client.endpoint(self.addin.home)
        for change, code in (({"token": "nope"}, "UNAUTHORIZED"), ({"protocol": 99}, "PROTOCOL")):
            message = {"id": 1, "protocol": where["protocol"], "token": where["token"], "cmd": "status", "params": {}}
            message.update(change)
            import socket

            with socket.create_connection((where["host"], where["port"])) as connection:
                connection.sendall(json.dumps(message).encode() + b"\n")
                response = json.loads(connection.makefile().readline())
            self.assertEqual(response["error"]["code"], code)

    def test_unknown_commands_and_parameters_are_explained(self):
        self.assertEqual(self.addin.error("nope")["code"], "UNKNOWN_COMMAND")
        error = self.addin.error("inspect", {"wat": 1})
        self.assertEqual(error["code"], "BAD_PARAMS")
        self.assertIn("'what'", error["hint"])
        self.assertEqual(self.addin.error("run", {})["code"], "BAD_PARAMS")
        self.assertEqual(self.addin.error("preview", {"view": "sideways"})["code"], "BAD_PARAMS")
        self.assertEqual(self.addin.error("inspect", {"limit": "many"})["code"], "BAD_PARAMS")


class Scripts(AddinCase):
    def test_a_run_is_kept_and_reports_what_changed(self):
        result = self.addin.ok("run", {"code": BOX})
        self.assertEqual(result["result"], {"volume": 24.0})
        self.assertEqual(result["changed"], {"bodies": "+1", "sketches": "+1", "timeline": "+2", "added": ["Sketch1", "Extrude1"]})
        self.assertEqual(result["issues"], [])
        self.assertEqual(self.bodies(), 1)

    def test_a_failed_run_changes_nothing(self):
        error = self.addin.error("run", {"code": BOX.replace("return {", "root.sketchs\nreturn {")})
        self.assertEqual(error["code"], "NO_MEMBER")
        self.assertTrue(error["details"]["rolled_back"])
        self.assertEqual(error["details"]["line"], 8)
        self.assertEqual(self.bodies(), 0)
        self.assertEqual(self.addin.design.timeline.count, 0)

    def test_a_probe_returns_its_result_and_keeps_nothing(self):
        result = self.addin.ok("run", {"code": BOX, "probe": True})
        self.assertEqual(result["result"], {"volume": 24.0})
        self.assertEqual(result["would_change"]["bodies"], "+1")
        self.assertNotIn("changed", result)
        self.assertEqual(self.bodies(), 0)

    def test_each_run_is_one_undo_step(self):
        self.addin.ok("run", {"code": BOX})
        self.addin.ok("run", {"code": BOX})
        self.assertEqual(self.bodies(), 2)
        undone = self.addin.ok("undo")
        self.assertEqual((undone["undone"], undone["changed"]["bodies"]), (1, "-1"))
        self.assertEqual(self.bodies(), 1)
        self.assertEqual(self.addin.ok("undo", {"steps": 5})["undone"], 1)
        self.assertEqual(self.bodies(), 0)

    def test_a_run_that_is_not_atomic_keeps_what_it_did_before_failing(self):
        error = self.addin.error("run", {"code": BOX.replace("return {", "root.sketchs\nreturn {"), "atomic": False})
        self.assertFalse(error["details"]["rolled_back"])
        self.assertIn("not atomic", error["hint"])
        self.assertEqual(self.bodies(), 1)
        self.assertEqual(self.addin.error("run", {"code": "return 1", "atomic": False, "probe": True})["code"], "BAD_PARAMS")

    def test_parameters_and_commands_reach_the_script(self):
        self.addin.ok("run", {"code": BOX})
        result = self.addin.ok("run", {"code": "return [ma.params.n, ma.inspect().summary.counts.bodies, ma.inspect('timeline').timeline.count, ma.describe('Sketches.add').signature]", "params": {"n": 3}})
        self.assertEqual(result["result"][:3], [3, 1, 2])
        self.assertIn("planarEntity", result["result"][3])

    def test_warnings_and_errors_in_the_timeline_are_reported(self):
        self.addin.ok("run", {"code": BOX})
        item = self.addin.design.timeline.item(1)
        item._health, item._message = 2, "The profile is gone."
        result = self.addin.ok("run", {"code": "return 1"})
        self.assertEqual(result["issues"], [{"index": 1, "name": "Extrude1", "state": "error", "message": "The profile is gone."}])
        self.assertEqual(self.addin.ok("inspect")["summary"]["issues"], 1)

    def test_a_preview_after_the_run(self):
        result = self.addin.ok("run", {"code": BOX, "preview": True, "view": "top", "inline": True})
        self.assertTrue(result["preview"]["path"].startswith(os.path.join(self.addin.project, ".mahito", "previews")))
        self.assertIn(b"view 10", base64.b64decode(result["preview"]["image_base64"]))


class Confinement(AddinCase):
    def test_capabilities_come_from_the_request_never_from_the_script(self):
        self.assertEqual(self.addin.error("run", {"code": "ui.messageBox('hi')"})["code"], "DENIED")
        self.addin.ok("run", {"code": "ui.messageBox('hi')"}, allow=["ui"])
        self.assertEqual(self.addin.app.userInterface._boxes, ["hi"])
        self.assertEqual(self.addin.error("status", allow=["everything"])["code"], "BAD_PARAMS")
        self.assertEqual(self.addin.error("run", {"code": "return 1", "allow": ["ui"]})["code"], "BAD_PARAMS")

    def test_files_stay_in_the_project_folder(self):
        code = "const o = design.exportManager.createSTEPExportOptions(%r); return design.exportManager.execute(o)"
        self.assertEqual(self.addin.error("run", {"code": code % "/tmp/mahito-test-escape.step"})["code"], "OUTSIDE_PROJECT")
        self.assertFalse(os.path.exists("/tmp/mahito-test-escape.step"))
        self.addin.ok("run", {"code": code % "out/part.step"})
        self.assertTrue(os.path.exists(os.path.join(self.addin.project, "out", "part.step")))
        self.assertEqual(self.addin.error("preview", {"out": "../shot.png"})["code"], "OUTSIDE_PROJECT")
        self.assertEqual(self.addin.error("export", {"out": "/tmp/mahito-test-escape.step"})["code"], "OUTSIDE_PROJECT")
        self.assertEqual(self.addin.error("run", {"code": code % "part.step"}, project=None)["code"], "OUTSIDE_PROJECT")

    def test_commands_write_inside_the_project(self):
        shot = self.addin.ok("preview", {"out": "shots/top", "view": "top", "width": 320, "height": 240})
        self.assertEqual(shot["path"], os.path.join(self.addin.project, "shots", "top.png"))
        with open(shot["path"], "rb") as picture:
            self.assertIn(b"320x240 view 10", picture.read())
        self.assertEqual(self.addin.app.activeViewport._orientation, 0, "the camera is put back")
        exported = self.addin.ok("export", {"out": "out/part.step"})
        self.assertEqual((exported["format"], os.path.exists(exported["path"])), ("step", True))
        self.assertEqual(self.addin.error("export", {"out": "part.xyz"})["code"], "BAD_PARAMS")


class Ceiling(AddinCase):
    config = {"allow_ceiling": ["fs"]}

    def test_the_fusion_side_can_cap_what_is_handed_out(self):
        self.assertEqual(self.addin.error("run", {"code": "ui.messageBox('hi')"}, allow=["ui"])["code"], "DENIED")
        self.assertEqual(self.addin.app.userInterface._boxes, [])
        self.addin.ok("run", {"code": "return 1"}, allow=["fs"])


class Busy(AddinCase):
    def test_a_second_request_is_told_busy_at_once(self):
        first = {}
        thread = threading.Thread(target=lambda: first.update(self.addin.call("run", {"code": BOX}, pump=False)))
        thread.start()
        time.sleep(0.1)  # the first request is now waiting for Fusion's main thread
        started = time.monotonic()
        error = self.addin.error("run", {"code": "return 1"}, pump=False)
        self.assertEqual((error["code"], error["retryable"], error["details"]["cmd"]), ("BUSY", True, "run"))
        self.assertLess(time.monotonic() - started, 0.5)
        status = self.addin.ok("status", pump=False)
        self.assertEqual((status["responsive"], status["busy"]["state"]), (False, "waiting"))
        while thread.is_alive():
            self.addin.app._pump(0.01)
        self.assertTrue(first["ok"])
        self.assertEqual(self.bodies(), 1)

    def test_a_request_fusion_never_picks_up_is_given_up_and_never_runs(self):
        error = self.addin.error("run", {"code": BOX}, pump=False, wait_ms=80)
        self.assertEqual((error["code"], error["retryable"]), ("UNRESPONSIVE", True))
        self.addin.app._pump(0.05)  # Fusion comes back: the abandoned request must not run now
        self.assertEqual(self.bodies(), 0)
        self.assertEqual(self.addin.ok("run", {"code": "return 1"})["result"], 1)

    def test_the_person_in_the_middle_of_a_command_is_not_interrupted(self):
        self.addin.app.userInterface._active_command = "SketchCreate"
        error = self.addin.error("run", {"code": BOX})
        self.assertEqual((error["code"], error["details"]["command"]), ("USER_BUSY", "SketchCreate"))
        self.assertEqual(self.bodies(), 0)
        self.addin.ok("inspect")  # looking is always fine
        self.addin.ok("run", {"code": BOX}, force=True)
        self.assertEqual(self.bodies(), 1)


class Sessions(AddinCase):
    def test_a_named_session_stays_on_its_document(self):
        first = self.addin.app.activeDocument
        first._name = "First"
        self.addin.ok("session.attach", {"name": "one", "document": "First"})
        made = self.addin.ok("session.new", {"name": "two"})
        self.assertEqual(made["document"], "Untitled")
        self.assertIsNot(self.addin.app.activeDocument, first)
        # "two" is in front; a run in "one" goes to the first document all the same.
        result = self.addin.ok("run", {"code": BOX}, session="one")
        self.assertEqual(result["document"], "First")
        self.assertEqual(first._design.rootComponent.bRepBodies.count, 1)
        listing = {entry["name"]: entry for entry in self.addin.ok("session.list")["sessions"]}
        self.assertEqual(set(listing), {"default", "one", "two"})
        self.assertEqual(self.addin.ok("inspect", session="two")["summary"]["counts"]["bodies"], 0)

    def test_a_session_without_a_document_says_so(self):
        self.assertEqual(self.addin.error("inspect", session="ghost")["code"], "NO_DOCUMENT")
        self.addin.ok("session.new", {"name": "gone"})
        self.addin.app.activeDocument.close(False)
        error = self.addin.error("inspect", session="gone")
        self.assertEqual(error["code"], "NO_DOCUMENT")
        self.assertIn("session attach gone", error["hint"])
        self.addin.ok("session.close", {"name": "gone"})
        self.assertEqual(self.addin.error("session.close", {"name": "gone"})["code"], "BAD_PARAMS")
        self.assertEqual(self.addin.error("session.attach", {"name": "default"})["code"], "BAD_PARAMS")
        self.assertEqual(self.addin.error("session.attach", {"name": "x", "document": "Nope"})["code"], "NO_DOCUMENT")

    def test_documents_with_the_same_name_are_told_apart_by_position(self):
        self.addin.ok("session.new", {"name": "second"})
        self.assertEqual([d["index"] for d in self.addin.ok("status")["documents"]], [1, 2])
        error = self.addin.error("session.attach", {"name": "x", "document": "Untitled"})
        self.assertEqual(error["code"], "BAD_PARAMS")
        self.assertIn("#2 'Untitled'", error["hint"])
        self.addin.ok("session.attach", {"name": "first", "document": "#1"})
        self.addin.ok("run", {"code": BOX}, session="first")
        self.assertEqual(self.addin.ok("inspect", session="first")["summary"]["counts"]["bodies"], 1)
        self.assertEqual(self.addin.ok("inspect", session="second")["summary"]["counts"]["bodies"], 0)
        self.assertEqual(self.addin.error("session.attach", {"name": "x", "document": "#3"})["code"], "NO_DOCUMENT")


class Snapshots(AddinCase):
    def test_a_snapshot_is_a_local_file_that_opens_as_a_new_document(self):
        self.addin.ok("run", {"code": BOX})
        saved = self.addin.ok("snapshot.save", {"name": "one box", "note": "before the second"})
        self.assertTrue(saved["path"].startswith(os.path.join(self.addin.project, ".mahito", "snapshots")))
        self.assertEqual((saved["name"], saved["counts"]["bodies"]), ("one box", 1))
        self.addin.ok("run", {"code": BOX})
        self.addin.ok("snapshot.save")
        listing = self.addin.ok("snapshot.list")["snapshots"]
        self.assertEqual([entry["counts"]["bodies"] for entry in listing], [2, 1], "newest first")
        original = self.addin.app.activeDocument
        restored = self.addin.ok("snapshot.restore", {"name": "one box"})
        self.assertEqual(restored["restored"], saved["id"])
        self.assertIsNot(self.addin.app.activeDocument, original)
        self.assertEqual(self.bodies(), 1, "the snapshot is in front")
        self.assertEqual(original._design.rootComponent.bRepBodies.count, 2, "the document it came from is untouched")
        self.assertEqual(self.addin.ok("snapshot.restore", {"name": "latest"})["restored"], listing[0]["id"])

    def test_a_snapshot_that_is_not_there_names_the_ones_that_are(self):
        self.addin.ok("snapshot.save", {"name": "start"})
        error = self.addin.error("snapshot.restore", {"name": "strat"})
        self.assertEqual(error["code"], "BAD_PARAMS")
        self.assertIn("start", error["hint"])
        self.assertEqual(self.addin.ok("snapshot.list", project=None)["snapshots"], [])

    def test_a_named_session_moves_to_the_restored_document(self):
        self.addin.ok("session.attach", {"name": "work"})
        self.addin.ok("run", {"code": BOX}, session="work")
        self.addin.ok("snapshot.save", {"name": "kept"}, session="work")
        self.addin.ok("run", {"code": BOX}, session="work")
        self.addin.ok("snapshot.restore", {"name": "kept"}, session="work")
        self.assertEqual(self.addin.ok("inspect", session="work")["summary"]["counts"]["bodies"], 1)


class Looking(AddinCase):
    def test_inspect_reports_the_sections_asked_for(self):
        self.addin.ok("run", {"code": BOX + "\n"})
        report = self.addin.ok("inspect", {"what": "summary,bodies,sketches,timeline,parameters,components,joints,issues,selection"})
        self.assertEqual(report["summary"]["counts"]["bodies"], 1)
        self.assertEqual(report["summary"]["design_type"], "parametric")
        self.assertEqual([body["name"] for body in report["bodies"]["items"]], ["Body1"])
        self.assertEqual([item["name"] for item in report["timeline"]["items"]], ["Sketch1", "Extrude1"])
        self.assertEqual(report["timeline"]["items"][1]["type"], "adsk.fusion.ExtrudeFeature")
        self.assertEqual(report["components"]["count"], 1)
        limited = self.addin.ok("inspect", {"what": ["timeline"], "limit": 1})
        self.assertEqual([item["name"] for item in limited["timeline"]["items"]], ["Extrude1"])
        self.assertIn("last 1 of 2", limited["timeline"]["truncated"])

    def test_inspect_lists_the_joints_of_the_assembly(self):
        self.addin.ok("run", {"code": BOX})
        self.addin.ok("run", {"code": BOX})
        made = self.addin.ok("run", {"code": """
            const input = root.joints.createInput(root.bRepBodies.item(0), root.bRepBodies.item(1))
            input.setAsRevoluteJointMotion(adsk.fusion.JointDirections.ZAxisJointDirection)
            const joint = root.joints.add(input)
            joint.name = "pivot"
            joint.jointMotion.rotationValue = deg(90)
            return root.allJoints.map(each => each.name)
        """})
        self.assertEqual(made["result"], ["pivot"])  # a vector from Fusion is an array in a script
        self.assertEqual(made["changed"]["added"], ["pivot"])
        report = self.addin.ok("inspect", {"what": ["summary", "joints"]})
        self.assertEqual(report["summary"]["counts"]["joints"], 1)
        self.assertEqual(report["joints"]["joints"]["count"], 1)
        joint = report["joints"]["joints"]["items"][0]
        self.assertEqual((joint["name"], joint["type"], joint["health"]), ("pivot", "revolute", "healthy"))
        self.assertAlmostEqual(joint["angle"], 1.570796, places=5)
        self.assertEqual(report["joints"]["as_built"], {"count": 0, "items": []})

    def test_describe_reads_the_api_that_is_loaded(self):
        kind = self.addin.ok("describe", {"target": "adsk.fusion.Sketches"})
        self.assertEqual(kind["type"], "adsk.fusion.Sketches")
        self.assertIn("add", [method["name"] for method in kind["methods"]])
        member = self.addin.ok("describe", {"target": "Sketches.add"})
        self.assertEqual(member["signature"], "add(planarEntity, occurrenceForCreation = None)")
        self.assertEqual(self.addin.ok("describe", {"target": "FeatureOperations"})["constants"]["NewBodyFeatureOperation"], 3)
        found = self.addin.ok("describe", {"target": "extrude"})
        self.assertIn("adsk.fusion.ExtrudeFeatures", [entry["type"] for entry in found["types"]])
        self.assertEqual(self.addin.error("describe", {"target": "Sketches.ad"})["code"], "NO_MEMBER")
        self.assertEqual(self.addin.error("describe", {"target": "zzzqqq"})["code"], "BAD_PARAMS")


SETUP = """
const input = cam.setups.createInput(adsk.cam.OperationTypes.MillingOperation)
const setup = cam.setups.add(input)
setup.name = "top"
const face = setup.operations.createInput(ma.params.strategy ?? "face")
face.displayName = "face top"
setup.operations.add(face)
return cam.setups.count
"""


class Manufacturing(AddinCase):
    def cam(self):
        return self.addin.ok("inspect", {"what": ["cam"]})["cam"]

    def test_a_design_has_no_cam_data_until_it_is_enabled(self):
        self.assertIsNone(self.addin.ok("run", {"code": "return cam"})["result"])
        self.assertEqual(self.cam()["enabled"], False)
        error = self.addin.error("cam.generate")
        self.assertEqual(error["code"], "NO_CAM")
        self.assertIn("cam enable", error["hint"])
        self.assertEqual(self.addin.ok("cam.enable"), {"document": "Untitled", "enabled": True, "created": True})
        self.assertEqual(self.addin.app.userInterface.activeWorkspace.id, "FusionSolidEnvironment", "back where the person was")
        self.assertEqual(self.addin.ok("cam.enable")["created"], False)
        self.assertEqual(self.addin.ok("run", {"code": "return cam.setups.count"})["result"], 0)

    def test_a_script_builds_a_setup_as_one_undo_step(self):
        self.addin.ok("cam.enable")
        made = self.addin.ok("run", {"code": SETUP})
        self.assertEqual(made["changed"], {"setups": "+1", "operations": "+1"})
        setup = self.cam()["setups"]["items"][0]
        self.assertEqual((setup["name"], setup["type"]), ("top", "milling"))
        self.assertEqual(setup["operations"], [
            {"name": "face top", "setup": "top", "strategy": "face", "toolpath": "no toolpath"}])
        self.assertEqual(self.addin.error("run", {"code": SETUP.replace("return", "throw new Error('stop')\nreturn")})["code"], "SCRIPT_ERROR")
        self.assertEqual(self.cam()["setups"]["count"], 1, "a failed run leaves the setups as they were")
        self.addin.ok("undo")
        self.assertEqual(self.cam()["setups"]["count"], 0)

    def test_generate_computes_what_is_missing_and_waits_for_it(self):
        self.addin.ok("cam.enable")
        self.addin.ok("run", {"code": SETUP})
        refused = self.addin.error("run", {"code": "return cam.generateAllToolpaths(false)"})
        self.assertEqual(refused["code"], "DENIED")
        self.assertIn("cam.generate", refused["hint"])
        done = self.addin.ok("cam.generate")
        self.assertEqual((done["computed"], done["already_valid"], done["problems"]), (1, 0, 0))
        self.assertEqual(self.addin.ok("inspect")["summary"]["counts"]["toolpaths"], 1)
        self.assertEqual(done["operations"][0]["toolpath"], "valid")
        self.assertEqual(done["operations"][0]["machining"]["seconds"], 6.8)
        again = self.addin.ok("cam.generate", {"setup": "top", "operation": "face top"})
        self.assertEqual((again["computed"], again["already_valid"]), (0, 1))
        self.assertEqual(self.addin.ok("cam.generate", {"all": True})["computed"], 1)
        error = self.addin.error("cam.generate", {"setup": "bottom"})
        self.assertEqual(error["code"], "BAD_PARAMS")
        self.assertIn("'top'", error["hint"])
        self.assertEqual(self.addin.error("cam.generate", {"operation": "bore"})["code"], "BAD_PARAMS")

    def test_an_operation_fusion_cannot_compute_is_reported_and_not_posted(self):
        self.addin.ok("cam.enable")
        self.addin.ok("run", {"code": SETUP, "params": {"strategy": "broken"}})
        self.assertEqual(self.addin.error("cam.post", {"post": "fanuc"})["code"], "NO_TOOLPATH")
        done = self.addin.ok("cam.generate")
        self.assertEqual(done["problems"], 1)
        self.assertEqual((done["operations"][0]["toolpath"], done["operations"][0]["error"]), ("no toolpath", "No passes to link."))
        error = self.addin.error("cam.post", {"post": "fanuc"})
        self.assertEqual(error["code"], "NO_TOOLPATH")
        self.assertIn("'face top'", error["message"])

    def test_post_writes_nc_code_inside_the_project_and_adds_nothing_to_the_document(self):
        self.addin.ok("cam.enable")
        self.addin.ok("run", {"code": SETUP})
        self.addin.ok("cam.generate")
        posted = self.addin.ok("cam.post", {"post": "fanuc"})
        path = os.path.join(self.addin.project, "nc", "1001.nc")
        self.assertEqual([entry["path"] for entry in posted["files"]], [path])
        with open(path) as source:
            self.assertIn("O1001", source.read())
        self.assertEqual((posted["setup"], posted["operations"], posted["post"]["name"]), ("top", 1, "FANUC"))
        self.assertEqual(self.cam()["nc_programs"]["count"], 0)
        named = self.addin.ok("cam.post", {"post": "grbl", "name": "bracket", "out": "nc/op1"})
        self.assertEqual(named["files"][0]["path"], os.path.join(self.addin.project, "nc", "op1", "bracket.nc"))

    def test_post_refuses_what_it_cannot_place_or_find(self):
        self.addin.ok("cam.enable")
        self.addin.ok("run", {"code": SETUP})
        self.addin.ok("cam.generate")
        self.assertEqual(self.addin.error("cam.post", {"post": "fanuc", "out": "../elsewhere"})["code"], "OUTSIDE_PROJECT")
        self.assertEqual(self.addin.error("cam.post", {"post": "fanuc", "name": "../1001"})["code"], "BAD_PARAMS")
        missing = self.addin.error("cam.post", {"post": "heidenhain"})
        self.assertEqual(missing["code"], "BAD_PARAMS")
        self.assertIn("cam posts", missing["hint"])
        several = self.addin.error("cam.post", {"post": "fan"})
        self.assertIn("2 post processors match", several["message"])
        self.assertIn("'FANUC Turning'", several["hint"])
        self.assertEqual(self.addin.error("cam.post", {"post": "fanuc", "setup": "bottom"})["code"], "BAD_PARAMS")
        self.assertFalse(os.path.exists(os.path.join(self.addin.project, "nc")), "a refused post writes nothing")

    def test_posts_searches_the_library(self):
        self.addin.ok("cam.enable")
        found = self.addin.ok("cam.posts", {"query": "grbl"})
        self.assertEqual((found["count"], found["posts"][0]["name"], found["posts"][0]["extension"]), (1, "Grbl", ".nc"))
        self.assertEqual(self.addin.ok("cam.posts", {"limit": 2})["truncated"], "showing 2 of 4; add a word or raise limit")


if __name__ == "__main__":
    unittest.main()

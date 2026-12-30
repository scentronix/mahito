"""Mahito's add-in as Fusion runs it, but on the stand-in in `fake/`: `ma` is started as a program,
talks to the add-in over its real port, and this thread plays Fusion's main thread.

Needs `cargo build` first. What only Fusion can show (that a command really rolls back, that the
shapes are right) is checked by hand and by `parity/`.
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
import unittest.mock

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BUILT = os.environ.get("MAHITO_BUILT") or os.path.join(ROOT, "target", "debug")
MA = os.path.join(BUILT, "ma.exe" if sys.platform == "win32" else "ma")

HOME = os.path.realpath(tempfile.mkdtemp(prefix="mahito-home-"))
os.environ["MAHITO_HOME"] = HOME
for _name in ("MAHITO_HOST", "MAHITO_SESSION", "MAHITO_DOCUMENT"):
    os.environ.pop(_name, None)
# Python finds an extension module by its file's name, which is not the one cargo gives it.
_built, _module = {
    "win32": ("mahito_fusion.dll", "_mahito.pyd"),
    "darwin": ("libmahito_fusion.dylib", "_mahito.abi3.so"),
}.get(sys.platform, ("libmahito_fusion.so", "_mahito.abi3.so"))
shutil.copyfile(os.path.join(BUILT, _built), os.path.join(HOME, _module))
sys.path[:0] = [HOME, os.path.join(ROOT, "tests", "fake"), os.path.join(ROOT, "addin", "Mahito")]

import _mahito  # noqa: E402,F401  (before the add-in, which would take the one in its own `lib`)
import adsk.core  # noqa: E402
import adsk.fusion  # noqa: E402
import Mahito  # noqa: E402


def tearDownModule():
    # Windows does not remove a module that is loaded, and this process has it loaded.
    shutil.rmtree(HOME, ignore_errors=sys.platform == "win32")


class Addin(unittest.TestCase):
    def setUp(self):
        adsk.core.Application._one = None
        self.app = adsk.core.Application.get()
        self.app.documents.add(0)
        self.folder = os.path.realpath(tempfile.mkdtemp(prefix="mahito-project-"))
        self.addCleanup(shutil.rmtree, self.folder)
        self.configure()

    def configure(self, **config):
        Mahito.stop(None)
        with open(os.path.join(HOME, "config.json"), "w", encoding="utf-8") as out:
            json.dump(config, out)
        Mahito.run(None)
        self.assertIsNotNone(Mahito._addin, self.note())
        self.addCleanup(Mahito.stop, None)

    def note(self):
        try:
            with open(os.path.join(HOME, "addin-error.txt"), encoding="utf-8") as note:
                return note.read()
        except OSError:
            return None

    def start(self, *args):
        return subprocess.Popen([MA, *args, "--json"], cwd=self.folder, stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE, text=True)

    def finish(self, process):
        """Plays Fusion's event loop until `ma` has its answer."""
        while process.poll() is None:
            self.app._pump()
            time.sleep(0.002)
        return json.loads(process.communicate()[0])

    def ma(self, *args):
        answer = self.finish(self.start("fusion", *args))
        self.assertTrue(answer["ok"], answer)
        return answer["result"]

    def fails(self, *args):
        answer = self.finish(self.start("fusion", *args))
        self.assertFalse(answer["ok"], answer)
        return answer["error"]

    def names(self):
        return [feature["name"] for feature in self.app.activeDocument.data["features"]]

    # -- scripts --------------------------------------------------------------------------------

    def test_a_script_is_one_step(self):
        script = "const a = root.sketches.add('XY'); a.name = ma.params.name; root.sketches.add('XY'); return a"
        out = self.ma("run", "-e", script, "--param", "name=outline")
        self.assertEqual(out["result"], {"$type": "adsk.fusion.Sketch", "name": "outline"})
        self.assertEqual((out["document"], out["changed"]["timeline"]), ("Untitled", "+2"))
        self.assertEqual(self.names(), ["outline", "Sketch2"])
        self.assertEqual(self.ma("undo")["changed"]["removed"], ["outline", "Sketch2"])
        self.assertEqual(self.names(), [])
        self.assertEqual(self.ma("undo")["steps"], 0)
        self.assertEqual(self.ma("redo")["changed"]["timeline"], "+2")
        self.assertEqual(self.ma("undo", "--steps", "0")["steps"], 0)
        self.assertEqual(self.names(), ["outline", "Sketch2"])

    def test_a_script_that_fails_leaves_nothing(self):
        error = self.fails("run", "-e", "root.sketches.add('XY')\nconsole.log('here')\nroot.sketches.item(0).name = ''")
        self.assertEqual((error["code"], error["details"]["line"]), ("FUSION_ERROR", 3))
        self.assertEqual((error["details"]["rolled_back"], error["details"]["logs"]), (True, ["here"]))
        self.assertEqual(self.names(), [])
        self.assertIn("a name cannot be empty", self.app.notes[0])
        error = self.fails("run", "--no-atomic", "-e", "root.sketches.add('XY'); throw new Error('no')")
        self.assertFalse(error["details"]["rolled_back"])
        self.assertEqual(self.names(), ["Sketch1"])

    def test_a_probe_is_thrown_away(self):
        out = self.ma("run", "--probe", "-e", "root.sketches.add('XY'); return root.sketches.count")
        self.assertEqual((out["result"], out["would_change"]["timeline"], self.names()), (1, "+1", []))

    def test_a_picture_of_a_probe_shows_what_it_made(self):
        seen = []
        save = adsk.core.Viewport.saveAsImageFile
        with unittest.mock.patch.object(adsk.core.Viewport, "saveAsImageFile", autospec=True,
                                        side_effect=lambda *args: seen.append(self.names()) or save(*args)):
            out = self.ma("run", "--probe", "--preview", "-e", "root.sketches.add('XY')")
        self.assertTrue(os.path.isfile(out["preview"]["path"]))
        self.assertEqual((seen, self.names()), ([["Sketch1"]], []))

    def test_what_fusion_warns_about_is_reported(self):
        issues = self.ma("run", "-e", "root.sketches.add('warn')")["issues"]
        self.assertEqual((issues[0]["state"], issues[0]["message"]), ("warning", "the profile is open"))

    def test_values_cross_as_what_they_are(self):
        out = self.ma("run", "-e", """
            const p = adsk.core.Point3D.create(1, 2.5, -3), a = root.sketches.add('XY'), b = root.sketches[0]
            return { p, list: root.allJoints, same: a.equals(b), none: root.sketches["nope"], cast: adsk.fusion.Design.cast(root),
                     cam, many: root.sketches.map((s) => s.name) }""")["result"]
        self.assertEqual(out["p"], {"$type": "adsk.core.Point3D", "x": 1, "y": 2.5, "z": -3})
        self.assertEqual((out["list"], out["same"], out["none"], out["cast"], out["cam"], out["many"]),
                         ([1, 2], True, None, None, None, ["Sketch1"]))

    def test_mistakes_are_explained(self):
        for script, code, says in [
            ("root.sketchs", "NO_MEMBER", "'sketches'"),
            ("root.sketches.add(3)", "TYPE_ERROR", "(planarEntity, occurrenceForCreation)"),
            ("design.rootComponent = 1", "READ_ONLY", "read-only"),
            ("adsk.fusion.Nope", "NO_MEMBER", "no class 'Nope'"),
            ("root.__class__", "NO_MEMBER", "__class__"),
            ("adsk.fusion.os", "NO_MEMBER", "no class 'os'"),
        ]:
            error = self.fails("run", "-e", script)
            self.assertEqual(error["code"], code, error)
            self.assertIn(says, json.dumps(error))

    # -- confinement ------------------------------------------------------------------------------

    def test_a_script_stays_inside(self):
        for script, capability in [
            ("app.executeTextCommand('x')", "text-commands"),
            ("ui.messageBox('hello')", "ui"),
            ("ui.commandDefinitions", "addins"),
            ("doc.close(false)", "cloud"),
            ("adsk.core.HttpRequest.create('http://x', 0)", "net"),
            ("root.sketches.add('XY').importSVG('/etc/hosts', 1)", "fs"),
            ("root.sketches.add('XY').importSVG('../x.svg', 1)", "fs"),
        ]:
            error = self.fails("run", "-e", script)
            self.assertEqual(error.get("details", {}).get("capability"), capability, (script, error))
            self.assertIn(error["code"], ("DENIED", "OUTSIDE_PROJECT"))
        self.ma("run", "-e", "root.sketches.add('XY').importSVG('/etc/hosts', 1)", "--allow", "fs")
        self.ma("run", "--no-atomic", "-e", "doc.close(false)", "--allow", "cloud")
        self.assertIsNone(self.app.activeDocument)
        self.assertEqual(self.fails("inspect")["code"], "NO_DOCUMENT")

    def test_another_machine_gets_a_folder_of_its_own(self):
        with open(os.path.join(HOME, "endpoint.json"), encoding="utf-8") as note:
            endpoint = json.load(note)
        there = {"MAHITO_HOST": "localhost", "MAHITO_PORT": str(endpoint["port"]), "MAHITO_TOKEN": endpoint["token"]}
        with unittest.mock.patch.dict(os.environ, there):
            self.assertEqual(self.ma("export", "a.f3d")["path"], os.path.join(HOME, "files", "a.f3d"))
            self.assertEqual(self.fails("export", os.path.join(self.folder, "a.f3d"))["code"], "OUTSIDE_PROJECT")
        with unittest.mock.patch.dict(os.environ, {**there, "MAHITO_TOKEN": "guess"}):
            self.assertEqual(self.fails("inspect")["code"], "UNAUTHORIZED")
        for missing in ("MAHITO_PORT", "MAHITO_TOKEN"):  # must not end up at the Fusion on this machine
            with unittest.mock.patch.dict(os.environ, {**there, missing: ""}):
                self.assertIn(missing, self.fails("status")["message"])

    def test_the_owner_has_the_last_word(self):
        self.configure(allow_ceiling=["fs"])
        self.assertEqual(self.fails("run", "-e", "1", "--allow", "cloud")["code"], "DENIED")
        self.ma("run", "-e", "1", "--allow", "fs")
        self.configure(project_ceiling=self.folder)
        self.ma("run", "-e", "1")
        self.folder = os.path.dirname(self.folder)
        self.assertEqual(self.fails("run", "-e", "1")["code"], "DENIED")

    # -- looking and writing --------------------------------------------------------------------------

    def test_reports_and_files(self):
        self.ma("run", "-e", "root.sketches.add('XY')")
        self.assertEqual(self.ma("inspect", "timeline")["timeline"]["count"], 1)
        shot = self.ma("preview", "--view", "top")
        self.assertEqual(shot["path"], os.path.join(self.folder, ".mahito", "previews", "fusion-top.png"))
        self.assertTrue(os.path.isfile(shot["path"]))
        self.assertEqual(self.ma("export", "out/a.f3d")["bytes"], len("archive"))
        self.assertEqual(self.fails("export", "../a.f3d")["code"], "OUTSIDE_PROJECT")
        saved = self.ma("snapshot", "save", "first try")
        self.assertTrue(os.path.isfile(os.path.join(self.folder, saved["file"])))
        self.assertEqual([s["name"] for s in self.ma("snapshot", "list")["snapshots"]], ["first try"])
        self.assertIn("first try", self.fails("snapshot", "restore", "nope")["hint"])
        self.app.activeDocument.close(False)  # as in a Fusion that was just started
        self.ma("snapshot", "restore", "latest", "-s", "again")
        self.assertEqual(self.ma("status")["documents"][0]["sessions"], ["again"])

    def test_the_api_describes_itself(self):
        self.app.activeDocument.close(False)  # it takes none
        found = self.ma("describe", "Sketches")
        self.assertIn("add(planarEntity, occurrenceForCreation) -> Sketch // Creates a sketch", found["methods"])
        self.assertIn("count: int (read-only)", found["properties"])
        member = self.ma("describe", "adsk.core.Point3D.create")
        self.assertEqual(member["signature"], "create(x: float, y: float, z: float) -> Point3D")
        self.assertIn("adsk.fusion.Sketches", self.ma("describe", "sketc")["matches"])
        self.assertEqual(self.fails("describe", "nosuchthing")["code"], "NO_MEMBER")

    # -- documents ------------------------------------------------------------------------------------

    def test_a_session_keeps_to_its_document(self):
        self.ma("session", "new", "bracket", "--units", "in")
        design = self.app.activeDocument._design
        self.assertEqual(design.fusionUnitsManager.distanceDisplayUnits, adsk.fusion.DistanceUnits.InchDistanceUnits)
        self.app._documents[0].activate()  # the person clicks another tab
        self.ma("run", "-e", "root.sketches.add('XY')", "-s", "bracket")
        self.assertEqual([len(d.data["features"]) for d in self.app._documents], [0, 1])
        status = self.ma("status")
        self.assertEqual([d["sessions"] for d in status["documents"]], [[], ["bracket"]])
        self.assertEqual(self.ma("session", "attach", "first", "--document", "#1")["document"], "Untitled")
        self.assertEqual(self.fails("session", "attach", "x", "--document", "Untitled")["code"], "NO_DOCUMENT")
        self.app._documents[1].close(False)
        self.assertIn("closed", self.fails("inspect", "-s", "bracket")["message"])
        self.assertEqual(self.ma("status")["closed_sessions"], ["bracket"])
        self.ma("session", "close", "bracket")
        self.ma("run", "--no-atomic", "-e", "app.documents.add(0)", "--allow", "cloud", "-s", "first")
        self.ma("run", "-e", "root.sketches.add('XY')", "-s", "first")
        self.assertEqual([len(d.data["features"]) for d in self.app._documents], [0, 1])
        self.ma("run", "--no-atomic", "-e", "doc.close(false)", "--allow", "cloud", "-s", "first")
        self.assertIn("closed", self.fails("inspect", "-s", "first")["message"], "it must not move to what is left")
        self.assertEqual(self.fails("inspect", "-s", "bracket")["code"], "NO_DOCUMENT")

    def test_the_person_goes_first(self):
        self.app.userInterface.activeCommand = "Extrude"
        error = self.fails("run", "-e", "root.sketches.add('XY')")
        self.assertEqual((error["code"], error["retryable"], self.names()), ("USER_BUSY", True, []))
        self.assertEqual(self.ma("status")["user_command"], "Extrude")
        self.ma("inspect")  # looking does not disturb
        self.ma("run", "-e", "root.sketches.add('XY')", "--force")

    # -- the line -------------------------------------------------------------------------------------

    def test_one_at_a_time_and_never_left_hanging(self):
        self.app.stuck = True  # a dialog is open
        first = self.start("fusion", "run", "-e", "root.sketches.add('XY')", "--wait-ms", "1500")
        time.sleep(0.5)
        self.assertEqual(self.fails("run", "-e", "1")["code"], "BUSY")
        status = self.ma("status")
        self.assertEqual((status["responsive"], status["busy"]["cmd"]), (False, "run"))
        answer = self.finish(first)
        self.assertEqual(answer["error"]["code"], "UNRESPONSIVE")
        self.app.stuck = False
        self.app._pump()
        self.assertEqual(self.names(), [], "what was given up on must not run later")

    def test_starting_and_stopping(self):
        self.assertIsNone(self.note())
        self.assertEqual(self.ma("status")["fusion"], "9.9.9")
        Mahito.stop(None)
        self.assertEqual(self.fails("status")["code"], "NOT_RUNNING")
        self.assertIsNone(self.app.userInterface.commandDefinitions.itemById("MahitoStep"))
        with open(os.path.join(HOME, "config.json"), "w", encoding="utf-8") as out:
            out.write("{")
        Mahito.run(None)
        self.assertIn("config.json is not JSON", self.fails("status")["hint"])


if __name__ == "__main__":
    unittest.main()

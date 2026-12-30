# Manufacturing (CAM)

Scripts build the manufacturing side of a document the way they build the model: through
Fusion's API, as one undo step. Three things a script cannot do have commands of their own.

## The loop

1. `cam enable`, once per document. A design has no CAM data until then, and `cam` is `null`.
2. `run` a script that makes a setup, picks tools and adds operations. `cam` is the document's
   `adsk.cam.CAM`.
3. `cam generate` computes the toolpaths and waits for them. It answers with each operation's
   toolpath state, Fusion's warning or error for it, and the machining time.
4. `inspect cam` shows setups, operations and NC programs at any time.
5. `cam post <post>` writes the NC code for a setup into the project folder. `cam posts <word>`
   searches Fusion's post processors.

## Things to know

- **A script cannot compute toolpaths.** They compute after the script's command has ended, so
  `generateToolpath` is refused in a script. Create operations in a script, then `cam generate`.
- **Undo covers CAM.** A setup or an operation a script made is gone after `undo`, and a script
  that throws leaves the setups as they were. `cam generate` is an undo step of its own: `undo`
  right after it takes the toolpaths back, and the next `undo` the script before it.
- **Parameters are set by expression**, as text: `"1 mm"`, `"0.75 * tool_diameter"`. A choice is
  a quoted word inside the text: `"'climb'"`. List what an operation takes with
  `input.parameters.toArray().map(p => p.name)`.
- **Strategies** are named as Fusion names them internally: `face`, `adaptive`, `contour2d`,
  `pocket2d`, `drill`, `bore`, `parallel`, ... `setup.operations.compatibleStrategies` lists the
  ones a setup takes.
- **Tools** come from tool libraries. Fusion's samples are under `systemlibraryroot://Samples/`.
  Reading a library is always allowed; changing one needs the `libraries` capability.
- **Posting is a command, not a script call.** `postProcess` writes wherever the NC program
  says and can open an editor, so scripts are refused it. `cam post` puts the file inside the
  project folder and opens nothing.

## A milling setup, a tool from the library and a facing operation

```js
const body = root.bRepBodies.itemByName("plate")
const setupInput = cam.setups.createInput(adsk.cam.OperationTypes.MillingOperation)
setupInput.models = [body]
const setup = cam.setups.add(setupInput)
setup.name = "top"
setup.parameters.itemByName("job_stockOffsetTop").expression = "1 mm"

const libraries = adsk.cam.CAMManager.get().libraryManager.toolLibraries
const library = libraries.toolLibraryAtURL(adsk.core.URL.create("systemlibraryroot://Samples/Milling Tools (Metric).json"))
const query = library.createQuery()
query.criteria.add("tool_type", value("face mill"))
const tool = query.execute()[0].tool

const input = setup.operations.createInput("face")
input.tool = tool
input.displayName = "face top"
input.parameters.itemByName("stepover").expression = "0.75 * tool_diameter"
const operation = setup.operations.add(input)
return { setup: setup.name, operation: operation.name, tool: tool.parameters.itemByName("tool_description").value.value }
```

Then:

```
ma cam generate
ma cam post fanuc --name 1001
```

## Drill a hole: the operation is told which hole by its face

```js
const setup = cam.setups.itemByName("top")
const body = root.bRepBodies.itemByName("plate")
const hole = body.faces.toArray().find(face => face.geometry.surfaceType === adsk.core.SurfaceTypes.CylinderSurfaceType)
const diameter = hole.geometry.radius * 2 // centimetres

const libraries = adsk.cam.CAMManager.get().libraryManager.toolLibraries
const library = libraries.toolLibraryAtURL(adsk.core.URL.create("systemlibraryroot://Samples/Hole Making Tools (Metric).json"))
const query = library.createQuery()
query.criteria.add("tool_type", value("drill"))
query.criteria.add("tool_diameter.min", value(diameter - 0.0001))
query.criteria.add("tool_diameter.max", value(diameter + 0.0001))
const found = query.execute()
if (found.length === 0) throw new Error(`no ${diameter * 10} mm drill in the library`)

const input = setup.operations.createInput("drill")
input.tool = found[0].tool
input.displayName = "drill hole"
input.parameters.itemByName("holeFaces").value.value = [hole]
const operation = setup.operations.add(input)
return { hole_mm: diameter * 10, operation: operation.name }
```

An operation that is missing something still gets created; `cam generate` is where it shows.
Without the `holeFaces` line above it answers:

```json
{ "name": "drill hole", "toolpath": "no toolpath", "error": "Hole Faces: No faces selected for drill operation." }
```

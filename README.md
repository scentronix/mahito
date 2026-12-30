# Mahito

Parametric CAD an agent can work in, with Autodesk Fusion or without it.

A design is a file. Scripts written against the object model of Fusion's API build it and change it,
on a solid modeller of Mahito's own, with nothing else running. When a person wants to go on by hand,
`ma push` rebuilds the design in Fusion as a native timeline: the same sketches, features,
parameters, components and joints. `ma pull` brings it back, with what was changed there.

```
$ ma new plate
$ ma run plate.js --param width=60 --preview
{
  "result": { "body": { "$type": "adsk.fusion.BRepBody", "name": "plate" }, "volume": 8.871238898038477 },
  "changed": { "bodies": "+1", "sketches": "+1", "added": ["Sketch1", "Extrude1", "Fillet1"], ... },
  "issues": [],
  "step": 2,
  "preview": { "path": ".mahito/previews/plate-iso.png", ... }
}
$ ma push
{ "in_fusion": "Untitled", "features": 3, "bodies": 1, "same": true, ... }
```

`same` is measured, not assumed: after a push, Mahito asks Fusion for the volume, area, centre,
extent, faces and edges of every body and compares them with its own.

## What it does

Checked against Fusion 2707 on macOS (Apple silicon).

**On its own**, without Fusion:

- sketches of lines, arcs and circles, with constraints and dimensions; parameters with expressions
  and units; extrude, revolve, hole, fillet, chamfer, shell, combine, mirror, rectangular and circular
  patterns; components, and joints that are rigid, revolute or slide;
- a script is one step of undo, one that fails changes nothing, and `--probe` shows the result of one
  and keeps nothing;
- pictures, and exports to STEP (exact), STL and 3MF.

Asked for something it does not have, such as a loft, a spline, a thread or sheet metal, it says so
and leaves the document alone. It never gives an approximation instead.

**With Fusion**, through an add-in:

- `push`, `pull` and `verify`;
- `ma fusion ...`: the same commands on the design that is open there, with all of Fusion's API, as
  steps in Fusion's own undo history that roll back when they fail;
- manufacturing: setups and operations from scripts, `cam generate`, `cam post`;
- Fusion's own exports (`.f3d`, IGES, SAT and more), snapshots, named sessions.

Not there yet: Windows (written for, never run there), prebuilt releases, pictures of toolpaths.
Mahito cannot write a `.f3d` itself: that takes Fusion, as `ma push` and
`ma fusion export out/plate.f3d`.

## Install

You need a Rust toolchain (1.99.1 or newer), and Python 3 for the tests. `nix develop` provides both.

```
scripts/build.sh             # target/release/ma, and the module the add-in loads
target/release/ma install    # only for Fusion: puts the add-in into its folder of add-ins
```

Put `target/release/ma` on your path. Fusion starts the add-in with itself; one that is running needs
a restart, also after an upgrade. `ma fusion status` says whether it can be reached, and
`ma uninstall` removes it. What the add-in keeps is in `~/.mahito`.

## Use

```
ma guide                 # the documentation, for people and agents: start, scripting, recipes, ...
ma run plate.js          # a script against the document in this folder
ma run -e 'return root.bRepBodies.count'
ma inspect bodies,parameters
ma preview --view top
ma undo
ma describe ExtrudeFeatures.createInput
ma export out/plate.step

ma push                  # into a new design in Fusion
ma verify                # do the two still have the same shapes?
ma pull                  # back into the document, as one step
ma fusion inspect        # what is open in Fusion
ma fusion cam generate
```

Run `ma` in your project's folder: that folder is where scripts may write files. Documents are JSON
meant to be read, compared and kept in version control. Their undo history is in `.mahito/` beside
them, which ignores itself there.

### With an agent

Over MCP (Claude Code shown; any client works the same way):

```
claude mcp add mahito -- ma mcp --project /path/to/project
```

It gets three tools: `run`, `call` and `guide`. An agent with a shell can use `ma` as it is.

### Fusion on another machine

The add-in listens on its own machine only. Give it a fixed port and token there, in
`~/.mahito/config.json`:

```json
{ "port": 47717, "token": "a long random string" }
```

Forward the port to yours (`ssh -L 47717:127.0.0.1:47717 fusion-box`) and point `ma` at it:

```
export MAHITO_HOST=127.0.0.1 MAHITO_PORT=47717 MAHITO_TOKEN='a long random string'
ma fusion status
```

Files are then written on that machine, in `~/.mahito/files`. The connection is not encrypted: keep it
inside a tunnel or a private network.

## Safety

Scripts cannot save, close or delete documents, touch cloud data or shared libraries, change
preferences, run text commands or add-ins, show dialogs, reach the network, or use files outside the
project folder. Each is a capability that only the person running Mahito can grant, as in
`ma run --allow fs ...`; for an MCP server it is fixed when it starts. While you are in the middle of a
command in Fusion, a script that would change the design is refused with `USER_BUSY`.

[docs/confinement.md](docs/confinement.md) says what this protects against, how, and where it ends.

## Development

```
nix develop               # or your own Rust and Python
scripts/test.sh           # format, lints and every test that needs no Fusion, in half a minute
parity/fusion.py cycle    # with Fusion open: pushes and pulls every parity case and compares
parity/fusion.py record   # with Fusion open: records what Fusion makes of them
```

[docs/design.md](docs/design.md) says how it is built and why.

## Licence

GPL-3.0-or-later. Mahito is not affiliated with Autodesk; Autodesk Fusion is a trademark of
Autodesk, Inc. The design owes a lot to [Baku](https://github.com/anomalyco/baku), which gives agents
hands in Blender.

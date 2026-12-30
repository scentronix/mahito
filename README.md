# Mahito

An agent's hands in Autodesk Fusion.

Mahito lets a coding agent work in the Fusion that is running on your machine: it runs scripts
against the open design, looks at the result, and takes back what went wrong. Every script is one
step in Fusion's undo history, a script that fails changes nothing, and a script cannot reach your
cloud data, your preferences or the files outside your project folder unless you say so.

```
$ ma run plate.js --param width=40 --preview
{
  "result": { "body": { "$type": "adsk.fusion.BRepBody", "name": "plate" }, "volume": 6 },
  "changed": { "bodies": "+1", "sketches": "+1", "timeline": "+2", "added": ["outline", "Extrude1"] },
  "issues": [],
  "preview": { "path": ".mahito/previews/default-iso-20261221-190243-790.png", ... }
}
```

## Status

Early, and honest about it. What works today, checked against Fusion 2707 on macOS (Apple
silicon):

- **Part modelling**: scripts as single undo steps, rollback on failure, probe runs that keep
  nothing, inspecting a design, looking up Fusion's API from the running Fusion, capturing the
  viewport, exporting (f3d, STEP, IGES, SAT, SMT, STL, 3MF, OBJ, USDZ), undo;
- **Assemblies**: components, occurrences and joints from scripts; `inspect joints`;
- **Manufacturing**: setups, tools and operations from scripts; `cam generate` computes toolpaths
  and reports each one; `cam post` writes NC code into the project folder;
- **Safety**: snapshots of the design as local files, named sessions, capabilities and the
  project folder;
- the `ma` command line and an MCP server with four tools.

Not done yet: Windows (the code is written for it and has never run there), pictures of
toolpaths, prebuilt releases.

## How it fits together

```
agent ──► ma (CLI or MCP server) ──► Mahito add-in inside Fusion ──► script engine ──► Fusion's API
              one JSON line over            Python, on Fusion's           Rust, loaded into
              localhost, with a token       main thread                   Fusion's Python
```

- **Scripts are JavaScript**, run by [Psychoscript](https://crates.io/crates/psychoscript), a
  confined interpreter with no file, network or process access of its own. Fusion's object model
  is mirrored into it from the running Fusion, so every class and member of the installed API is
  there under its real name, and nothing else is.
- **The add-in** (`addin/Mahito`) is a thin layer of Python: a socket, a queue onto Fusion's main
  thread, and the commands. It runs each script inside one Fusion command, which is what makes it
  one undo step and lets Fusion roll it back.
- **One definition per command** (`crates/mahito-spec`) produces the CLI subcommand, the MCP
  schema and the function scripts call as `ma.<name>()`.

`docs/design.md` has the reasoning and the measurements behind these choices.

## Install

You need Fusion, a Rust toolchain (1.99.1 or newer) and Python 3 on the path. With Nix,
`nix develop` provides both.

```
scripts/build.sh             # target/release/ma, and the script engine as the module Fusion loads
target/release/ma install    # copies the add-in into Fusion's add-ins folder
```

Put `target/release/ma` on your path. Start Fusion (or, if it is running: Utilities > Add-Ins >
Scripts and Add-Ins > Mahito > Run), then:

```
ma status
```

After an upgrade, `ma install` again and restart Fusion: a running Fusion keeps the engine it
loaded. `ma uninstall` removes the add-in again. Mahito keeps its endpoint file, log and previews in
`~/.mahito`.

## Use

```
ma guide                 # the built-in documentation, also what agents are told to read
ma status                # is Fusion reachable, what is open, is it busy
ma inspect               # what is in the design
ma run box.js            # run a script
ma run -e 'return root.bRepBodies.count'
ma run risky.js --probe  # run it, show the result, keep nothing
ma undo                  # take the last step back
ma preview --view top    # a picture of the viewport
ma describe ExtrudeFeatures.createInput
ma export out/part.step
ma snapshot save before-fillets    # a copy to come back to: ma snapshot restore before-fillets
ma session new bracket             # a named session stays on its document: ma -s bracket run ...
```

Manufacturing, once the model is there (`ma guide cam`):

```
ma cam enable            # once per document
ma run setup.js          # a script makes the setup, picks tools, adds operations
ma cam generate          # compute the toolpaths; reports state, warnings, machining time
ma cam post fanuc        # NC code into ./nc
```

Run `ma` from your project's folder: that folder is where scripts may write files.

### With an agent

Over MCP (Claude Code shown; any MCP client works the same way):

```
claude mcp add mahito -- ma mcp --project /path/to/project
```

The agent gets four tools: `run`, `call`, `guide` and `status`. Capabilities given to `ma mcp`
(`--allow ...`) are fixed for the server's life; no tool parameter can widen them.

An agent with a shell can also just use `ma`; `ma guide` tells it how.

### Fusion on another machine

By default the add-in listens on localhost only. To drive a Fusion on another machine, give its
add-in a fixed port and token in `~/.mahito/config.json` on that machine:

```json
{ "port": 47717, "token": "a long random string" }
```

Forward that port to yours (`ssh -L 47717:127.0.0.1:47717 fusion-box`) and point `ma` at it:

```
export MAHITO_HOST=127.0.0.1 MAHITO_PORT=47717 MAHITO_TOKEN='a long random string'
ma status
```

File paths in commands are then paths on the Fusion machine, and `--project` names a folder
there. The connection is not encrypted, so keep it inside a tunnel or a private network rather
than setting `"bind": "0.0.0.0"` on an open one.

## Safety

- **Rollback.** A script that throws, or runs past its limits, leaves the design as it was.
- **Undo.** Each successful run is one step in Fusion's own undo history.
- **Confinement.** Scripts cannot save, close or delete documents, touch cloud data or shared
  libraries, change preferences, run text commands, load add-ins, show dialogs, reach the network,
  or use file paths outside the project folder. Each of those is a capability only the person
  running Mahito can grant: `ma run --allow fs,cloud ...`. `ma guide confinement` lists them.
- **Not interrupting you.** A command that changes the design is refused with `USER_BUSY` while
  you are in the middle of a Fusion command, and a second command gets `BUSY` at once instead of
  queueing behind the first.

`docs/confinement.md` describes what this protects against, how it is enforced, and where it ends.

## Development

```
nix develop            # or bring your own Rust and Python
scripts/test.sh        # format, lints, Rust tests, and the Python suites
```

None of the tests need Fusion: `fake/adsk` is a small stand-in for Fusion's Python API, shaped
like the real thing, and the suites run the real engine and the real add-in against it.
`ma install --link` links the source tree's add-in into Fusion instead of copying it.

What Fusion really does is only ever settled against Fusion. `spike/` holds what was used for
that: a development-only add-in that runs Python sent to it over localhost, the probes that
established the facts in `docs/design.md`, and `dev_reload.py`, which reloads the add-in and the
engine into a running Fusion. `ma install` never installs any of it; see `spike/README.md`.

## Licence

GPL-3.0-or-later. Mahito is not affiliated with Autodesk; Autodesk Fusion is a trademark of
Autodesk, Inc. The design owes a lot to [Baku](https://github.com/anomalyco/baku), which does the
same for Blender.

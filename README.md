<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/mahito-dark.svg">
    <img alt="Mahito" src="assets/logo/mahito-light.svg" width="440">
  </picture>
</p>

Mahito is parametric CAD that an agent can work in. The agent describes a part in a script, written in [Psychoscript](https://crates.io/crates/psychoscript), and `ma push` rebuilds the result in Autodesk Fusion with every feature in the timeline.

It has a solid modeller of its own and needs no other program. A script stays inside the project folder unless you allow more, one that fails changes nothing, and a design is a text file that you can diff.

Runs on macOS (Apple silicon), Windows and Linux (x64 and ARM64). Works with Autodesk Fusion 2707, and without it.

<p align="center">
  <img alt="A bearing block made feature by feature: base, housing, bore, bearing seat, rounds, screw holes, chamfers" src="assets/readme/build.gif" width="640">
</p>

## There and back

| `ma run examples/bearing-block.js` | `ma push` |
| :---: | :---: |
| ![The bearing block in Mahito](assets/readme/in-mahito.png) | ![The same bearing block in Autodesk Fusion](assets/readme/in-fusion.png) |
| Mahito, without Fusion | The same design in Fusion, as native features |

```console
$ ma new bearing-block
$ ma run examples/bearing-block.js --preview
{
  "result": { "volume": 93.71633060756409, "faces": 33 },
  "changed": { "bodies": "+1", "sketches": "+5", "parameters": "+22", "timeline": "+13", ... },
  "issues": [],
  "preview": { "path": ".mahito/previews/bearing-block-iso.png", ... }
}
$ ma push
{ "in_fusion": "Untitled", "features": 13, "bodies": 1, "same": true, ... }
```

`ma push` rebuilds the design in Fusion with Fusion's own sketches, constraints, features, parameters, components and joints. Change a parameter there and it follows. `ma pull` brings the design back, with what was changed by hand.

`same` is measured, not assumed: Mahito asks Fusion for the volume, area, density, centre and extent of every body, and for the surface, area and centre of every face, and compares them with its own.

### A larger example

A downhill bike frame with its swingarm, linkage and shock, which an agent modelled after a single picture:

<p align="center">
  <img alt="The bike frame being made step by step: bottom bracket, frame, seat tube, shock mount, swingarm, linkage, shock" src="assets/readme/frame-build.gif" width="640">
</p>

| [`examples/downhill-frame`](examples/downhill-frame) | `ma push` |
| :---: | :---: |
| ![The bike frame in Mahito](assets/readme/frame-in-mahito.png) | ![The same bike frame in Autodesk Fusion](assets/readme/frame-in-fusion.png) |

```console
$ cd examples/downhill-frame
$ ma new downhill-frame
$ for part in parts frame swingarm linkage shock; do ma run $part.js; done
$ ma push
{ "in_fusion": "Untitled", "features": 249, "bodies": 25, "same": true, ... }
```

In Fusion it has a timeline of 249 items, which rebuilds without a warning when the parameter `tube` goes from 36 to 35 mm. `ma run view.js` takes a picture from the same side.

## Install

**macOS** (Apple silicon) and **Linux** (x64 and ARM64), in a terminal:

```sh
curl -fsSL https://github.com/scentronix/mahito/releases/latest/download/install.sh | sh
```

**Windows**, in PowerShell:

```powershell
irm https://github.com/scentronix/mahito/releases/latest/download/install.ps1 | iex
```

This installs `ma`, puts it on your path, and adds Mahito to Fusion's add-ins if Fusion is there. No administrator is needed. Run it again to upgrade; on Windows, quit Fusion first. The files are also under [Releases](https://github.com/scentronix/mahito/releases), and the first lines of [install.sh](scripts/install.sh) and [install.ps1](scripts/install.ps1) say what can be chosen.

**With npm**, on all three, for Node.js 18 or newer:

```sh
npm install -g mahito
```

If you have Fusion, also run `ma install`, which adds Mahito to its add-ins. To upgrade, `npm install -g mahito@latest` and `ma install` again; on Windows, first quit Fusion and stop the MCP servers that run `ma`. Without installing, `npx -y mahito` is `ma`: `npx -y mahito guide`.

Fusion starts the add-in with itself; one that is running needs a restart, also after an upgrade. `ma fusion status` says whether it can be reached. If you install Fusion later, run `ma install`. What the add-in keeps is in `~/.mahito`.

To remove Mahito, on Windows first quit Fusion and stop the MCP servers that run `ma`. If you have Fusion, run `ma uninstall`, which takes the add-in out of it. Then `npm uninstall -g mahito`, or delete `~/.local/bin/ma` and `~/.local/lib/mahito`, or on Windows `%LOCALAPPDATA%\Programs\Mahito`. The line for your path is in `~/.zprofile` or your bash profile, on Linux in `~/.zshrc` or `~/.bashrc`, and on Windows in your account's environment variables.

### From source

On a Mac with an Intel processor, or to work on Mahito. With [Nix](https://nixos.org/download), or Rust 1.99.1 or newer. On a Mac with an Intel processor it has to be Rust, because the Nix shell does not support it:

```sh
git clone https://github.com/scentronix/mahito.git && cd mahito
nix develop -c scripts/build.sh
```

Without Nix that is `scripts/build.sh`, on Windows in Git Bash. Put `target/release/ma` on your path, and for Fusion run `ma install`.

## Use it with an agent

This text tells an agent all it needs to begin:

```text
I want to design parts with Mahito: https://github.com/scentronix/mahito

- Get the program `ma`. The README of that repository has the install
  command for macOS, Windows and Linux. On a Mac with an Intel processor
  it has to be built from source, which the README explains too.
- If this machine has Autodesk Fusion, ask me to restart it afterwards.
  Mahito does not need Fusion.
- Run `ma` in the folder of my project. If you would rather use MCP, add
  a server named mahito that runs `ma mcp --project <that folder>`. On
  Windows, when ma came from npm, that is
  `cmd /c ma mcp --project <that folder>`.
- Your scripts can write files in that folder only. Do not give `ma` the
  option --allow unless I ask for it.
- See if it works: `ma status`, `ma new part`, and then
  `ma run -e 'return root.bRepBodies.count'`, whose result is 0.
- Before the first part, read `ma guide`, `ma guide scripting` and
  `ma guide recipes`. `ma describe ExtrudeFeatures` looks up a class of
  the API. The MCP server has the same texts in its tool `guide`.
- Save the output of `ma guide skill` as a skill named mahito, where you
  keep your skills, for example `~/.claude/skills/mahito/SKILL.md`. Then
  you know in later sessions when to use `ma`.
```

## What it does

Scripts are written against the object model of Fusion's API, so an agent that knows Fusion already knows Mahito.

```js
const s = root.sketches.add(root.xYConstructionPlane)
s.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(mm(60), mm(40), 0))
const plate = root.features.extrudeFeatures.addSimple(
  s.profiles.item(0), value("8 mm"), adsk.fusion.FeatureOperations.NewBodyFeatureOperation)
return plate.bodies.item(0).volume   // cm³, as in Fusion
```

**On its own:**

- **Sketches** of lines, arcs, circles, ellipses and splines, also from an SVG file, with constraints and dimensions, and parameters with expressions and units.
- **Features**: extrude and revolve (also of ellipses and splines), sweep along lines and arcs, loft between simple sections, hole at a sketch point or placed on a face, also up to another one, tapped hole, thread, fillet, chamfer, shell, combine, mirror, and patterns in rows, in a circle and along a path, of bodies, features and components. Bodies can be moved, copied, removed, scaled, and split by a plane, a flat face, a line, a circle or a cylinder, as can faces.
- **Sheet metal**: rules for the thickness, the bends and their reliefs; base and contour flanges, edge flanges with mitred corners, and hems. Bends unfold, and refold with what was cut in the flat.
- **Construction**: planes that are moved, tilted, tangent, halfway or through points, and axes and points where edges, faces and planes meet. Sketches and features built on them follow.
- **Assemblies**: components, and joints that are rigid, revolute or slide. `ma interference` lists the parts that overlap, `ma clearance` measures the room between two.
- **Safe to try**: a script is one step of `undo`, one that fails changes nothing, and `--probe` shows what one would do and keeps nothing.
- **Materials**, from a list or your own by name and density, for the mass and its centre.
- **Pictures**, and exports to STEP (exact), STL and 3MF, and of a flat face, a sketch or the flat pattern of sheet metal to DXF, for laser cutters, routers and water jets.

**With Fusion open:**

- **`push`, `pull` and `verify`** between the document and a design in Fusion.
- **`ma fusion ...`**: the same commands on the design that is open there, with all of Fusion's API, as steps in Fusion's own undo history that roll back when they fail.
- **Manufacturing**: setups and operations from scripts, `cam generate`, `cam post`.
- **Fusion's own exports** (`.f3d`, IGES, SAT and more), snapshots and named sessions.

### What needs Fusion

Mahito's modeller is a subset of Fusion's. Asked for more, it says so and leaves the document alone; it never gives an approximation instead. Then `ma fusion run` does the work in Fusion itself. Not in Mahito's own modeller:

- lofts along rails and centre lines or tangent to a face, of slots and other outlines that go round without a corner, of profiles with a hole, or between sections with different numbers of edges, other than a circle and a regular polygon of four to eight;
- sweeps along other curves than lines and arcs, ribs, modelled and tapered threads, drafts, forms and surfaces;
- moving and offsetting faces, scaling more in one direction than in another, splitting by a curved line, a body or a free-form face, and STEP import;
- a taper, sweep or loft of a profile with an ellipse or a spline in it, construction planes, axes and sheet metal on the sides those make, and text and offsets in sketches;
- cylindrical, pin-slot, planar and ball joints, and as-built joints;
- rows and paths of a pattern along some edges, where a line or an axis does;
- fillets, chamfers and shells on free-form and elliptical faces, and some where many faces meet, reported as `NEEDS_FUSION`;
- toolpaths, drawings, simulation, and writing a `.f3d`.

Where two faces only just touch, as with a hole exactly as wide as a plate is thick, the two modellers may divide the same shape into faces and edges differently. `push` then says so, with `same: false` and what differs. If there is sheet metal in the document, it fails with what differs and keeps nothing.

Where a sketch leaves something open, such as the length of a line, a changed parameter can move it to another place in Mahito than in Fusion. Give what matters a dimension.

The add-in has not been tried in a Fusion on Windows.

## Use

| On a document | What it does |
| --- | --- |
| `ma guide` | The documentation: start, scripting, recipes, fusion, cam, confinement |
| `ma run plate.js` | Run a script against the document in this folder |
| `ma run plate.js --param width=60 --probe` | Try it with another width, and keep nothing |
| `ma inspect bodies,parameters` | Describe what is in it |
| `ma preview --view all` | Take a picture: front, top, right and iso in one, with a scale |
| `ma diff --preview` | Say what the last step did to the shape, with a picture of it |
| `ma undo` | Take the last step back |
| `ma describe ExtrudeFeatures.createInput` | Look something up in the API |
| `ma export out/plate.step` | Write a STEP, STL or 3MF file |
| `ma export out/plate.dxf` | Write a flat face for cutting, at 1:1 |
| `ma export out/tray.dxf --flat-pattern` | Write sheet metal rolled out flat, with its bend lines |

| With Fusion | What it does |
| --- | --- |
| `ma push` | Rebuild the document in a new design in Fusion, and its sheet metal with `--sheet-metal` |
| `ma verify` | Compare the shapes, threads and densities of the two |
| `ma pull` | Bring the design back into the document, as one step |
| `ma fusion inspect` | Describe what is open in Fusion |
| `ma fusion cam generate` | Compute the toolpaths |

Run `ma` in your project's folder: that folder is where scripts may write files. Documents are JSON meant to be read, compared and kept in version control. Their undo history is in `.mahito/` beside them, which ignores itself there. To make the next command faster, `ma` keeps designs that it worked out in your home folder, in `~/.mahito/worked-out`: at most 256 MB for all projects together. That folder can be deleted at any time, but not the `.mahito/` beside your documents: the undo history is in there.

### Fusion on another machine

The add-in listens on its own machine only. Give it a fixed port and token there, in `~/.mahito/config.json`:

```json
{ "port": 47717, "token": "a long random string" }
```

Forward the port to yours (`ssh -L 47717:127.0.0.1:47717 fusion-box`) and point `ma` at it:

```sh
export MAHITO_HOST=127.0.0.1 MAHITO_PORT=47717 MAHITO_TOKEN='a long random string'
ma fusion status
```

Files are then written on that machine, in `~/.mahito/files`. The connection is not encrypted: keep it inside a tunnel or a private network.

## Safety

Scripts cannot save, close or delete documents, touch cloud data or shared libraries, change preferences, run text commands or add-ins, show dialogs, reach the network, or use files outside the project folder. Each is a capability that only the person running Mahito can grant, as in `ma run --allow fs ...`; for an MCP server it is fixed when it starts. While you are in the middle of a command in Fusion, a script that would change the design is refused with `USER_BUSY`.

[docs/confinement.md](docs/confinement.md) says what this protects against, how, and where it ends.

## Development

| Command | What it does |
| --- | --- |
| `nix develop` | Opens a shell with Rust and Python. Without Nix, use your own Rust, and a Python for the tests of the add-in |
| `scripts/test.sh` | Runs format, lints and every test that needs no Fusion, in under a minute |
| `MA=target/release/ma cargo run --release --example bench` | Times `ma` and sizes its answers against targets, after `cargo build --release`. `push` and `verify` run only when named, with Fusion open. macOS and Linux |
| `SEEDS=1000..3000 cargo test -p mahito-headless --test random -- --nocapture` | Makes that many random parts and checks what is true of any part, about 1,000 a minute. With Fusion open, `cargo run --example parity cycle 0..50` pushes and pulls them |
| `cargo run --example parity cycle` | Pushes and pulls every parity case and compares. Fusion has to be open |
| `cargo run --example parity record` | Records what Fusion makes of them. Fusion has to be open |

The parity cases are designs, nearly all of them small, that were built in Fusion once and measured. The tests hold Mahito's modeller to those numbers. [docs/design.md](docs/design.md) says how it is built and why.

To release, merge the release PR. [release-please](https://github.com/googleapis/release-please) keeps that PR up to date, and takes the next version and `CHANGELOG.md` from the commit messages, which therefore follow [Conventional Commits](https://www.conventionalcommits.org). Before 1.0.0 a `feat` or a `fix` raises the last number, and a breaking change the middle one. The checks of the PR start once someone approves them there. They also test Windows, Linux on ARM and the npm package, as those of `main` do. Other PRs leave these out, which keeps their checks fast. Merge once the check `passed` is green: it waits for all the others. After the merge GitHub tests, builds and publishes the release for macOS, Windows and Linux, and to npm while the repository variable `PUBLISH_TO_NPM` is `true`.

## Licence

[MIT](LICENSE). A release has the notices of the libraries in it in `THIRD-PARTY-NOTICES`. Mahito is not affiliated with Autodesk; Autodesk Fusion is a trademark of Autodesk, Inc. The design owes a lot to [Baku](https://github.com/anomalyco/baku), which gives agents hands in Blender.

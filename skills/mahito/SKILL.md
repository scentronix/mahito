---
name: mahito
description: Design and change physical parts with Mahito's parametric CAD command, `ma`. Use it when someone wants a part, enclosure, case, bracket, mount, adapter, jig or fixture designed or changed, needs a STEP, STL, 3MF or DXF file, wants something for 3D printing, laser cutting or CNC machining, or is working on a design in Autodesk Fusion.
---

# Mahito

Mahito is parametric CAD for agents: scripts build and change a design through the command `ma`, with or without Autodesk Fusion.

## Is it there?

Run `ma --version`. If there is no `ma`, the README says how to install it: https://github.com/scentronix/mahito#readme

## Before the first part

Read `ma guide`, `ma guide scripting` and `ma guide recipes`. They hold what this file does not.
Read `ma guide fusion` before working in Fusion, and `ma guide cam` before making toolpaths.

## The order of work

Run `ma` in the folder of the project.

1. `ma status`: which designs are here already.
2. `ma new <name>`: a new design, if there is none to change.
3. `ma run <script.js>`: build or change it with a script.
4. `ma preview`: take a picture, then open it and look before going on.
5. `ma export <file>` for a STEP, STL, 3MF or DXF file, or `ma push` to rebuild it in Fusion.

Give `ma` the option `--allow` only when the user asks for it.

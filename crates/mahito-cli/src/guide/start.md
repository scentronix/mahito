# Mahito

Mahito is parametric CAD for agents. A design is a file, `plate.mahito`, that scripts build and
change: parameters, sketches with constraints, features, components, joints. Nothing else has to
run. When a person wants to go on by hand, or the work needs more, `ma push` rebuilds the design in
Autodesk Fusion as a native timeline, and `ma pull` brings it back.

The scripts are the same in both places. They are written against the object model of Fusion's API.

## The loop

```
ma new plate                       # an empty document, plate.mahito
ma run plate.js --preview          # a script, then a picture of what it made
ma inspect bodies,parameters       # what is there now
ma diff --preview                  # what the last step did to the shape
ma interference                    # do any parts overlap
ma undo                            # that was wrong
ma export out/plate.step           # step, stl or 3mf
ma export out/plate.dxf            # a flat face or a sketch, for cutting
ma export out/tray.dxf --flat-pattern   # sheet metal rolled out, with its bend lines
ma push                            # the same design in Fusion, timeline and all
```

1. `ma status`: which documents are here, and whether Fusion can be reached.
2. `ma run`: a script that makes one sensible change. If it throws, nothing it did is kept; if it
   finishes, it is one step for `undo`.
3. Read what comes back: `result`, `changed`, and `issues`, the features that have a warning or an
   error now. A feature that has lost what it stood on is left out until that is mended. When the shape
   matters, look at it: `ma preview`, or `--preview` with the run. `--view all` shows it from four sides
   in one picture, and `ma preview --component lid` only that part. `ma diff` says what the last step
   did to the shape: the volume it added and removed, and where. `--preview` shows that in colour.
4. Not sure it will work? `ma run --probe` runs the script to the end, returns its result and throws
   the changes away.

## Things to know

- **Centimetres and radians**, whatever unit the document shows. `mm(40)` is 4, `deg(90)` is π/2,
  and `value("40 mm")` is an expression in the document's own terms.
- **Read `ma guide scripting` before the first script**, and `ma guide recipes` for scripts to
  start from. `ma describe <name>` looks up the API: do that instead of guessing.
- **Mahito's own modeller does part of what Fusion does**: sketches of lines, arcs, circles,
  ellipses and splines, also from a file with `sketch.importSVG("logo.svg", x, y, scale)`; extrude
  (also thin, from a face, up to one, and into a new component), revolve (also from a face, up to
  one, and into a new component), sweep along lines and arcs, loft without rails between sections
  with as many corners (or a circle or point) and no holes, hole, tapped hole, thread, fillet,
  chamfer, shell, combine, mirror, patterns, also of components and along a path; sheet metal rules,
  base, edge and contour flanges, hems, unfold and refold; construction planes, axes and points;
  components, joints that are rigid, revolute or slide; materials, for the mass. Profiles with an
  ellipse or a spline are only extruded and revolved, neither tapered nor thin, nor up to what
  slants or is round, and their sides take no shell, fillet, chamfer, construction plane or axis, or
  sheet metal. Asked for more, it changes nothing and says so: `NO_MEMBER` for a part of the API it
  does not have, `NEEDS_FUSION` for a shape it cannot make. It never gives an approximation and
  calls it the real thing.
- **The document is plain JSON**, so it can be compared, reviewed and kept in version control. Undo
  history is beside it in `.mahito/`, which ignores itself there.
- **Files stay in the project folder**, the one `ma` was started in. `ma guide confinement` says
  what else a script may not do.
- **With Fusion open**, `ma fusion ...` has the same commands for the design in front there, and
  more: `ma guide fusion`.

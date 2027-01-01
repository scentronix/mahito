# Design notes

How Mahito is built, and why that way. Measurements are from Fusion 2707.1.38 on macOS (Apple
silicon).

```
              script (JavaScript, against the object model of Fusion's API)
                                      │
                               mahito-script ── policy: what a script may reach
                            ┌─────────┴──────────┐
                     mahito-headless       mahito-fusion ── add-in ── Fusion
                            │                    │
        mahito-model: document, evaluation       │
                            │                    │
        mahito-kernel: solids                    │
                            └── mahito-cli ── mahito-link
                           ma run, push, pull    one JSON line over localhost
```

## The document is the source

A document holds what a person would say about a design: parameters, sketches with their constraints, a
timeline of features with expressions in it, components, joints. No geometry but where a sketch lies on
a face, or on a plane that can tilt and is not across a curve, which depends on where that was before,
and which way a row goes along an edge: all the rest is worked out from it. Only what comes out otherwise
than up to 0.1.4 is marked as well, for the format to follow from the document alone: an edge that runs or
a pattern that turns the other way, a joint that is driven and takes other parts along (all `otherwise`), and
a joint that sits elsewhere on a face (`elsewhere`). So it is small, it can be read and compared as text, and
it can be built again somewhere else, which is what `push` does.

The alternative was to write Fusion's `.f3d`. That format is undocumented and holds Fusion's own
modelling kernel's data; a file written from the outside would at best open without its history. A
design rebuilt through the API is a real one: a person can change a parameter and it follows.

## One script, two hosts

Scripts use Fusion's API because agents know it, because it is documented, and because a script then
works in both places. The engine knows nothing of the API but which parts are closed to scripts. It asks
a *host* for members by name and gets values and objects back:

- **mahito-headless** answers from a document. The classes it has are listed in `api.txt`, with names
  and argument lists as Fusion has them. A name that is not in the list is an error which says that
  Fusion may have it, never a silent `undefined`; a use it does not cover is `NEEDS_FUSION`.
- **mahito-fusion** answers from the running Fusion, by reflection. Nothing about the API is written
  down there, so it is complete for every version. About 550 methods have several signatures and are
  declared `(*args)` in Python: their parameter names come from the documentation string.

The commands `inspect`, `measure`, `interference`, `clearance`, `preview`, `export`, `push` and `pull`
are scripts too (`mahito-script/src/builtins`), so there is one of each, and what they report means the
same on both sides. They get a few services that scripts do not, such as checked file paths. DXF and
flat patterns are Mahito's alone: Fusion's API has no way to write a face as DXF, its export of a sketch is a
preview, which may change or go, and that of a flat pattern crashed Fusion twice: do not call it.

Scripts run in [Psychoscript](https://crates.io/crates/psychoscript), an interpreter with no file,
network or process access. A run works on a copy: a document changes when a script has finished, or
not at all.

## The modeller

A solid is a closed shell of flat facets, and each facet belongs to a face that knows its exact
surface: a plane, cylinder, elliptical cylinder, cone, sphere or torus, or a free-form one, which is a
B-spline, rational or not.

- **Booleans work on facets.** Cutting triangles by triangles has few cases, and all of them can be
  got right. Which side a piece is on is decided per connected patch, by winding number, so a near miss
  cannot tear a solid open. A result that does not close is an error, never a solid. To make it close,
  points up to 0.16 µm apart may become one, if no wall is lost by it. The exact surfaces stay as they are.
  Facets can have a sliver that the exact faces do not, and it would fold over when its corners move to
  their exact places: these become one point then.
- **Everything reported is computed from the surfaces.** Edges are where two surfaces meet; volumes,
  areas and centres are integrals over the exact faces. The volume of a cylinder is π r² h to the last
  digits, whatever its facets are. (Of an ellipse a hundred times as long as wide it is right to 5e-9.) The
  distance between two bodies is as exact. What they have in common is a boolean, on facets that are made
  finer where the two surfaces are close. Where it is thinner than those can hold, it is reported without a
  volume.
- **Free-form is as exact as numbers get, not by formula.** Where a B-spline surface meets another surface
  there is no curve to write down. So points of such an edge are moved onto both surfaces, and what is
  between them is worked out from both surfaces again, in smaller steps until that changes nothing past
  1e-9 cm. Where two surfaces barely cross that is not always reached, and up to 1e-6 cm is let pass.
  The integrals along the edges take smaller steps in the same way. The tests hold volumes to 1e-9 of their
  value like that, also with coarse facets, and to 3e-8 where a side is a thousandth as thick as it is wide, or
  a hundred times as far from the axis it turns about. A face that cannot be measured so is refused. The curve that
  scripts and STEP files get for the edge goes through more and more points of it, until it is within 1e-6 cm
  of both surfaces also between them. If it does not get there, the cut is refused. Edges between ordinary
  faces that have no formula get theirs in the same way, but keep what they have where that does not work
  out: in 4000 random parts 29 of 11 551 were not within 1e-6 cm, and the worst was 0.012 cm off. A face that
  is a piece of a plane, cylinder or cone is made one, with nothing lost.
- **Facets are made smaller where a free-form face is almost level with another one.** Facets are up to a
  thousandth of their radius beside the surface, and where two faces graze that decides what is cut. They get
  a corner in the place where the surfaces are level, too. Then the result is checked. Where one solid goes
  through the other, its two pieces at the cut have to be on different sides of it. Every edge has to run
  along both surfaces, and the way they say, and to have a length and its curve. With their points on the
  exact surfaces the facets still have to close, none may be folded over but the narrowest slivers, and every
  face has to have a size. Where that does not work out, the cut is refused: mostly where two faces only just
  touch, or nearly do.
- **What is drawn with a spline has exactly that side.** Extruded, its surface has the control points of the
  curve twice, and turned, those of the curve and an arc together. An ellipse makes an elliptical cylinder,
  which has a formula and no seam, and goes through a boolean like the round ones. The curves of one sketch
  plane are cut into facets at places that go by the curve alone, and a spline also where any part of it
  ends. So sides from the same curve fit each other, whichever features they are of.
- **A side with a crease in it is refused**, also if that is where it closes on itself. A corner in a section
  is where one side ends and the next begins.
- **Fillets and chamfers are solids**: the sliver between the edge and its round, swept along the edge,
  then taken away outside or added inside.
- **References say where a thing came from** ("the side of extrusion 2 made by line 3"), so that they
  still hold after a parameter has changed. Where a cut has left two pieces from the same place, they are
  told apart by what is around them, and if that is the same, by where they lie among each other. Of a
  body in pieces, each piece stays the body it was, whichever becomes the largest. When a piece goes, what
  was done to it goes to the one that is left, and returns with it. A feature whose reference finds
  nothing any more, or that does not work out for another reason, is left out of the model and reported as
  an issue, so that a change can be made first and mended afterwards. Adding one that does not work out is
  an error.
- **What was worked out is kept**, in `~/.mahito/worked-out`, for the next command. It is not beside the
  document, because a project can come from somebody else, and what is read there goes for the design.
  Such a file is used only for the same text of a document and the same build of `ma`, told by its
  sources and compiler, because all builds between two releases have one version. It can never be told
  from the answers whether there was one, so it holds exactly what the text works out to. That is not
  always what the script left that wrote the document: round faces stay divided where a feature asked for
  it that is gone by now. So the text is worked out once more before it is kept, with every boolean,
  blend, shell and thread taken over whose input is the same to the last bit, with what was measured of a
  free-form body that is, and with the features before the first change. The bodies after every feature would take 35 MB for a design with 111
  features, 50 times what is there at the end, so only those 1, 3, 7, 15 … features before the end are
  kept, which take 4 MB. A change goes on from the nearest of them. Reading an older document can change it
  (`touching`, below). It is kept under the text in the file all the same, with what reading it changed.

What this cannot do is refused: sweeps along curves other than lines and arcs, and lofts along rails or
along a centre line or tangent to a face, to which Fusion fits its faces in a way nobody has found; fillets,
chamfers and shells on free-form and elliptical faces; tapers, sweeps and lofts of a profile with a spline or
an ellipse; construction planes and axes on the sides those make, joints on elliptical edges, and sheet metal
from or beside them; a profile over an edge that has no formula, which the sketch on its face cannot show, and a
sketch with a curve from an edge that has lost it; and fillets that meet in a free-form corner.

## Push and pull

Fusion cannot follow Mahito's references, and the order of faces and edges is not the same in the two.
A document is therefore turned into an *outline*, where each face, edge and profile is told by where it
is and how large. Any program with the same shape can find it by that. `push` hands an outline to a
script that builds it with Fusion's features; `pull` is a script that reads Fusion's timeline into one.

Then both sides are measured and compared, body by body: volume, area, centre and extent, and then every
face by its surface (the axis and radius of a cylinder), area and centre, each paired with one of the
other side. Totals alone miss a small hole in the wrong place. Edges are not compared, because Fusion
divides some where they cross the seam of a cylinder or a torus. Threads are, one by one, as a shape does
not show them, and so are construction planes, axes and points, and the density of every body, its mass by
its volume. The answer says `same`, or what differs. A pull that finds something the document cannot hold
changes nothing and lists it.

Of a material only the name and the density count, and they have to be the same everywhere. So Mahito has
a list of its own, from standards and handbooks, and nothing out of Autodesk's libraries, which also
differ from one installation to the next. A push takes a material that is in the design already if both
fit, and otherwise makes one by copying another and setting its density. A pull keeps both of whatever it
finds, also of what nothing is made of. What a component gives to new bodies cannot be read in Fusion, so
a push notes it on the component, and a pull takes it from there. If somebody gives a component another
material in Fusion, the note stays as it was, and the pull says so if none of its bodies is of it. A body
that a feature joins into another or cuts away whole is told along with that feature, as it is of its own
material again once that is suppressed.

Flanges, unfolds and refolds are made by calls that Fusion's API marks as a preview, which Autodesk may
change. So they are all in one file, `sheet.js`, and a push makes them only with `--sheet-metal`. Before it
opens a design it looks each call up in Fusion's API, by its name only. If one fails later, or if the two are
not the same, everything is taken back.
A pull reads the edges and faces of sheet metal from just before each feature. For a contour flange it looks for
the sketch whose lines lie on the walls, and refuses if that is not one.

A push leaves the document's name and a digest of its text in the design, and beside the document, where
a pull writes them too. So a pull can tell a document that was changed since, on another machine as well,
and stops instead of replacing it. A pull leaves the design as it is, also this note in it. Which design
it read, by the id of the root component, it notes beside the document only. Every new design in Fusion
is called Untitled, so without either note a document of that name is taken for another design's.

## Comparing two steps

`diff` works out the document at both steps, and reads the history without adding to it.

- **Bodies** are paired by id, then by name, then by shape. A pair is the same by what `verify` calls the
  same: 1 in 2000 for the whole body, 1 in 10 000 for each face, 1 in a million for the density. The name of
  its material has to be the same too, which `verify` does not ask. A pair that is made of something else has
  its `material` and `mass_kg` in `before` and `after`. Where the shapes differ, each is taken from the
  other, which is what was added and what was removed. The two have to add up: what was added less what was
  removed is the difference of the two volumes, to 1 in a million. If they do not, or the modeller cannot
  take one from the other, the body has a `problem` in place of numbers that may be wrong.
- **Features** are paired by id, then by name. Where a thing it refers to lies, and even what that is
  called, can follow from an earlier feature. So the references of both steps are looked up in one of the two
  models, just before the feature, and are the same if they find the same thing there. It is the model where
  both find it by its name, if there is one: another thing can lie where a lost one was.
- **A pull numbers everything anew.** With one in between, ids mean nothing, and only names and shapes pair
  things. Of features only the dimensions are compared then.
- **A parameter was renamed** if another has its place in an expression that is otherwise the same. Two that
  have the same value have nothing to do with each other.
- **The picture** has no colour where one body lost what another got, as when two are combined. A body that
  only came to lie in another has. Nor is there a colour, but a `problem`, for what lies in a body whose own
  change could not be worked out.

## What is right is what Fusion does

`parity/cases` holds scripts for every feature and its odd corners, and `parity/golden` what Fusion
measured for each. The tests hold the modeller to those. With a Fusion that is running,
`cargo run --example parity record` records them again, and `cycle` in place of `record` takes every
case through a push and a pull. The case `downhill-frame` is the example of that name, measured after each
of its features. Some of what all that settled:

- A partial revolution starts towards the sketch's normal, whichever way its axis was drawn.
- `setAllExtent` with the symmetric direction cuts one way only, without a word, and so does
  `setOneSideExtent` through all in the negative direction. Mahito refuses both and says what to use.
- Through all fails in a component that stands away from the origin: "body not found to extrude through".
  `push` moves the component to the origin just before the cut and reverts that after it. Making the cut puts
  back a component that is grounded to its parent, and undoes what joints were driven to: `push` drives those again.
- A cut in a component that also stands in a component older than it finds "No target body!", unless its profile or
  its points are proxies in the first occurrence there is from the root down. `push` gives those there.
- `boundingBox` is a little too large. `preciseBoundingBox` is not, and the reports use it.
- Fusion's best measure of a body with a free-form edge is off by up to 1 in 50 000 in the parity cases, and
  by 1 in 5000 for some random parts. `push`, `pull` and `verify` therefore call a difference below 1 in
  2000 the same. Free-form faces are no better: beside an integral that needs no modeller, a loft from a
  square to a circle with a round hole came out 1 in 12 500 too large. Mahito agrees with that integral to
  1e-9 of the volume, and the tests hold it to that.
- The curve in which Fusion cuts a torus with a plane is only near the real one: a flat face of 1.8755 cm²
  came out 3.2e-4 cm² too large, and the volume off by 1.7e-4 cm³. So `parity cycle <from>..<to>` can
  fail on a random part that Mahito makes right.
- `BRepFace.area` and `centroid` are off by up to 6 % for a face with an edge that is no line, circle or
  ellipse, and there is no better way to ask. Its surface is exact. Such a face is held to 10 %, any
  other to 1 in 10 000, and all of them to their surface.
- The side of an extruded spline has the control points of the sketch, and a closed one has its seam where the
  spline begins. An ellipse makes an `EllipticalCylinder` without one, and one with two axes as long a plain
  `Cylinder`. Turned, both make a rational B-spline, of one piece for each quarter turn. A taper makes sides
  that are only fitted to the true ones, also from an ellipse, so Mahito has none for these.
- A free-form face that closes on itself has an edge there, its seam. Once a cut leaves it nowhere to go
  all the way round, the seam divides it: a round loft cut in half has one side or two, depending on which
  half is left. When a join closes the ring again Mahito makes it one face; Fusion was not asked.
- What a body says of itself (`volume`, `area`, `physicalProperties`) can be off by several per cent.
  `getPhysicalProperties` with the highest accuracy is not, and `measure` uses it.
- A dimension below zero is measured on the other side, and the side it is drawn on first stays the
  positive one. A line that such a dimension turns round takes nothing with it: what is measured from
  the line stays on the side it was. (At exactly zero Fusion forgets which side a dimension was drawn on.
  Mahito forgets that of an aligned distance only.)
- A feature is made from exactly the profiles that were picked, and follows each for itself. One is found
  again by any piece of its boundary that is still there: a curve between the same two others, with the
  profile on the same side. Curves that are drawn later count for nothing, nor do those that only run
  between two of the profiles. One that has no such piece left is lost, and the feature goes on without
  it. If all of them are, each is what its own curves still bound on the sides it was on: all of a circle
  whose other half was left out by a line, once that line is gone.
- A fitted spline is of degree 5 with five spans between two points, and of all such curves the one that
  bends the least. The numbers in that, in `fitted.rs`, are lengths too, so a spline does not scale with
  its points.
- A tangent at the end of a spline pulls as hard as the curve ran there when the tangent was made, and
  keeps to that when points move. Of two, both get the mean. Fusion does not tell how hard, so the document
  keeps it and `pull` reads it off the control points. `push` says so if a tangent made anew pulls otherwise.
- A point in the middle of a circle that is put on it goes to the left.
- A point put on an ellipse or a spline goes to where the curve is nearest, and the curve stays. From the
  middle of an ellipse that is the side its second axis points to. A dimension from end to end of an
  ellipse's axis keeps its first end, one for a radius changes only that, and an ellipse with its centre fixed
  turns when its axis gets a direction. Where anything else takes an ellipse or an elliptical arc follows no
  rule that was found, and is refused: to touch a line, one of 3 by 1.5 turned by 6.6 degrees and shifted by
  8 mm where 7 mm straight up would do. So is a line that is made perpendicular to an ellipse.
- A sketch on a face with an ellipse in its outline has that ellipse with its centre alone: it has no lines for
  its axes, and `majorAxisLine` is null. A spline there is a `SketchFixedSpline` with the control points of the
  edge, which it shows none of, and `isFixed` is false. One that closes without a corner is periodic, and told
  without the knots at its ends that only repeat, while its edge is told with all. It runs as the edge does. When the body comes to go down
  instead of up, one that was projected by itself begins at its other end, and one that came with a closed side of
  the body goes on as it was. What the open ones of a face do then is not the same at both ends of the body, and
  Mahito refuses that.
- Such a sketch goes on following its face. Where an edge becomes one of another kind, as when a slanted cut
  is made level, so does its curve, and curves come and go with the edges. In Mahito they only change kind.
  An export as DXF refuses a sketch that others have come for.
- Fusion refuses a whole DXF if a layer in it names no plot style (group 390).
- `importSVG` takes any unit of an SVG file for 1/96 inch, whatever its width and viewBox say. It leaves out
  what is in an `<a>` or a symbol, stops for good at a number it cannot read, and is `true` all the same,
  also for a file that is broken. Mahito says so in `notes`, and a broken file is an error.
- It reads no styles, and draws what the file hides. Clip paths and masks cut nothing. Ends within 1e-4 cm
  of each other become one point, and lines shorter than that are left out. A circle and an ellipse come
  with a free point where they start.
- Circles and arcs stay round in it under a transform that stretches them, arcs with two radii are not turned
  or scaled at all, and a control point on an end of its curve is dropped, for another curve than the file
  has. Mahito refuses those: what the sketch has is what the file shows. Half an ellipse comes out as the
  wrong half without a rule.
- What comes from an SVG file is fixed, and shows no more than its ends and centres: an ellipse has no axes, and
  a spline of one Bézier curve no control points. Its circles and arcs run to the right, about a normal that
  looks away. In an outline the edge that a feature leaves in the plane of the sketch goes by that, so that a
  joint on it looks the other way than on a drawn one, but in a hole it runs as that of any other. A script draws
  such an arc with `addByCenterStartEnd`, and turns a circle over with `Sketch.move`, as a push does. It can draw
  such a spline as a `SketchFixedSpline` only, and fix neither that nor its ends. One whose ends meet has no ends
  then: asking for them is an error. A push puts a fixed point there. An end of one that meets an end of another
  curve can stay a point of its own: `merge` ties the two with a coincident constraint, and a pull makes them one
  again.
- Where two curves of a sketch share a part, that counts once. Two closed splines that cross are one up to
  1e-4 cm from each other, so also two through the same points that begin at different ones. Two that don't
  meet are always two, also at 1e-6 cm. Mahito takes parts that lie as close for one too, as of an ellipse and
  an arc of it typed in to a few decimals. Where the regions still don't add up it gives none, and says so.
- Arcs of one circle, and lines in one line, that follow each other in an outline make one face, whatever
  sweeps it, a wall, a base flange and a loft too. Measured: radii 1e-6 cm apart still do and 2e-6 do not, and
  directions 0.8e-10 apart do and 1.2e-10 do not, however long the lines are. Mahito joins what is less than
  1e-6 cm and 1e-10 apart, and centres as radii. The sketch and the profile keep the pieces.
- Arcs of one ellipse do so too, up to 2e-7 cm apart and not from 3e-7 on, also where one is told by its other
  axis first. Splines never do, not even the two halves of one. Extruded again on top of itself a spline goes on
  in the same face, but only where both are of the same part of it. Turned to both sides, a spline and an ellipse
  make a face on each side of the profile, where a circle makes one.
- When such pieces come apart later, a fillet, a chamfer and a shell on their side are on all of them, but not on
  what a cut had parted from the one that was picked, and a plane is on the larger one. A row along its edge, an
  edge flange and a hem take one by a rule that was not found, so with all that takes a single edge they are
  `NEEDS_FUSION` until the pieces are one again. So the side has the names of all its pieces
  (`f2:side:f1.c3+f1.c5`) and is found by any of them, also when they only come together later. A sketch with the
  outline of a piece then has a line with no edge under it, and Fusion loses its plane too.
- Features are marked for this (`joined`). Those of a document of up to 0.1.4 are not, and keep their pieces
  whatever becomes of them, and with these the sketches, projections and rows on them. A push says it, as Fusion
  has no such pieces.
- A tangent handle at an inner point of a spline, a curvature handle and a smooth constraint change the
  curve by a rule that was not found. A spline whose control points are not those Mahito finds is refused.
- A revolution by more than 360 degrees is a full turn, and so is a symmetric one, whose angle counts for
  each side, from 180 degrees on. The angle stays as it was written. Only 0 degrees is refused.
- Of the two angles of a revolution the first goes towards the sketch's normal and the second against it. Either
  can be below zero, and then the profile is not in it. Together they make a whole turn from 360 degrees on.
- A revolution up to something turns towards the sketch's normal until it meets all of its plane, also past the
  axis. A profile of which a part never does goes nearly all the way round, and Mahito refuses it, with round
  faces and bodies. It has an angle all the same, which says 0 and counts for nothing.
- The profile of an extrusion is the section its tapers lean from, on both sides, also where the solid does
  not reach it. The walls of the two sides are faces of their own, unless they go straight on. Walls that
  lean inwards until they meet end there, in a point or a ridge.
- An extrusion that starts at an offset does as if its profile were there: distances and tapers count from it.
  The offset is along the sketch's normal, also when the extrusion goes the other way.
- An extrusion up to a flat face, or from one, goes to all of the plane the face is in, however small the face
  and on whichever side it is. The offset goes out of the face, along the normal of a plane, or along that of the
  profile for a vertex. Only a slanted plane that cuts through the profile stops where the two meet, and
  Mahito refuses that and one with profiles on both sides of it, as it does a face with straight sides open
  over the profile, where Fusion fails.
- A round face is lengthened too, but goes no further round than it is. Of a body, or a face that is chained, it
  is the first surface over each point of the profile, or with `isMinimumSolution` false the last. All of the
  profile has to be covered. With something on both sides of the profile it goes along the normal, unless
  `directionHint` says otherwise; the direction of the extent never counts, and for a flat face neither does the
  hint. A made one reads its hint as the way it went, so `pull` keeps only what changes that. A distance from a
  round face moves that face, so both ends are alike. Mahito goes up to a body by cutting a longer extrusion
  with it.
- A flat face that is extruded or revolved counts from its normal, out of its body. Faces and profiles that
  touch become one outline, in which sides that are in line are one. Faces at several heights each start at
  their own. If they look different ways, which one counts goes by the order they were picked in without a rule
  that was found, so Mahito refuses that. The feature follows the height of its face, but when an earlier one
  puts a hole in it, Fusion goes on with the outline there was. Mahito then says that it cannot. The body of the
  face is among the `bodies` of a feature that makes a new one, after that.
- An extrusion or a revolution into a new component makes two steps: the placement, at no transform, and the feature,
  which is in the new component and counts its name from 1 there. The sketch stays where it was. The operation reads
  back as a new body, so `pull` tells it by its profile, which is of another component. Deleting the feature leaves
  the component. `push` can only make it at no transform, and refuses one that was moved, or that has to begin
  elsewhere for its joints.
- A thin extrusion is a profile without the same profile moved inwards. Corners stay sharp, a line going
  straight on and an arc round its circle, and what vanishes between two walls is left out. When nothing is left
  open inside, Fusion refuses it. A wall that leans is as thick as it is square to itself. What is left open can
  grow a new part where the walls draw apart on the way; where a part closes Fusion ends all of the wall, or
  part of it, and Mahito refuses that. The inside of an open profile is what it bounds with a line from end to
  end, or if that is nothing the left of the way it was drawn. Its ends are square to it; with a taper they are
  not in a plane, and Mahito refuses that. The feature gives its open profile back as a `Path`.
- A taper or an angle of a revolution that is given as a number is rounded to 0.1 degree. An expression is
  not, so `push` sends expressions.
- Through everything, a new body or a join ends where whatever is visible in the design does. Mahito refuses
  that, but keeps one that a document already has. A cut or an intersection comes to the same however far it goes.
- A name that is taken gets the lowest number that is free: `lid (1)`. Sketches, planes, joints and
  bodies only look at their own kind in the component, other features at all of its features, and
  components at the whole design with its root. Of the names Fusion gives out itself, only those of
  sketches, bodies and components are numbered.
- Joints of every kind are numbered together, and the name Fusion gave one follows its motion: `Revolute 1`
  made rigid is `Rigid 1`, and `hinge` stays `hinge`.
- With its profile in the middle of the path, the first distance of a sweep is for the side the profile's
  plane looks to, whichever way the path was drawn. A path that begins past the profile moves it from
  where it is, as if the two were tied together.
- `createPath` follows a single curve until more than one goes on. A collection it takes as it is, also when
  it is told to chain.
- With its profile at an end of an open path, a sweep has one distance, and it is `distanceOne` that sets
  it. A `distanceTwo` is ignored without a word. Its parameter is an `AgainstDistance` if the path goes
  against the normal of the profile's plane. A distance above 1 goes on past the end of the path in
  Fusion; Mahito refuses that.
- A loft goes from corner to corner, in as many sections as it has, and its sides are straight across at
  each of them. The corners of a section belong to those of the one before it that make it turn the least. Of
  a circle and a square, a quarter of the circle goes to each side. How far along a section is, is the sum of
  the mean distances between it and those before, over 14 points of each edge with its corners. Between
  sections every point goes along a cubic, with the speed that the parabola through the section and its two
  neighbours has there. Two sections alone are joined by straight lines. A side that is a piece of a plane,
  cylinder or cone is made one. From a circle to one beside it Fusion makes an
  `EllipticalCone`; here that is a free-form face of the same shape, with a seam.
- A direction at the end of a loft is `weight` times the distance between the sections, at the angle to the
  normal, away from the section at both ends; its sign counts for nothing. That distance is between where the
  outlines would balance if they were wires. Along a side with unlike corners the direction changes evenly
  before it is made as long as that, so the side is bowed. The speed of the next section changes too, at each
  corner by how far that one goes, by a rule with cases that was fitted to what Fusion made (`share` in
  `loft.rs`). Between polygons all this is within 1e-13 cm of Fusion's, between circles within 1e-6. With three
  sections it is known up to 80 degrees and at 90, for four not at all. Above 90 Fusion divides the edges of
  polygons, nobody knows where.
- A loft that is level at a point gets there with `weight` times the way it had to go sideways, twice that
  from the corners of a polygon. From a circle only the way to its axis counts, not how far the point is
  beside it. Such a dome is up to 1.5e-4 cm from round (2 cm wide each way, 4 high): the way to the axis is a
  quintic for each quarter turn, with the value and two derivatives of a circle at the quarters, where it is
  exact.
- With a direction, the circle a loft starts from does not stay one on the way. The speeds are only worked
  out at the quarters, from where it begins on, with a cubic between two: a direction has the slope of a
  circle there, and what else a speed has that of the parabola through its neighbours.
- A closed loft goes on from its last section to its first as between any others.
- A circle begins at -x of its sketch. Those of a loft all begin where the last in its list does, and the
  distances between them are taken from there.
- A circle that goes to a triangle is in three even parts, but they begin 1.2 degrees beside its corners. With
  only one of them measured, that is refused.
- An end of a loft has its weight numbered before its angle. A free one has no numbers. A section between
  others has no end condition, and to ask for it is an error, also for a loft that is closed.
- The first circle of a loft runs the way it was drawn, or as the edge of its face does, and the others about
  the way the loft goes, or against it, as that one does. On a cylinder or cone, or a part of one, which is
  always between parallel planes, they run about the way the loft goes at the start and against it at the end,
  however they were drawn, as with an extrusion that has a taper. Where a join makes all of an end of one body
  meet all of an end of another, the edge there keeps its direction.
- The axis of a cone between two sections points to its narrower end, and that of a cylinder from the first
  section to the last, as do the straight edges between two sides. A circular pattern about one goes round that
  way.
- A curve that is cut inside a free-form face is a `NurbsCurve3D`, also where it is a circle. A straight
  one stays a line.
- Of a loft, the volume Fusion gives can be off as well: of five squares 56.30308 cm³, where its own surfaces
  hold 56.29354. The area of a round one with a condition or a point is off by up to 1 in 5500.
- A thread is not modelled, but the cylinder it is on gets the diameter it has: the middle of what the
  standard allows for the crests, so 9.85 mm for M10x1.5 6g on a shaft and 8.526 mm for 6H in a hole,
  whatever it was drawn as. A chamfer at its end keeps its size and moves along, as do the tip of a hole
  and any round that goes over into the cylinder. A cone that was drawn stays. Of two threads on one
  face the last decides. The sizes are computed from ISO 965-1 and ASME B1.1, not taken from Fusion.
  Only how it rounds them is its own, and four of its sizes that differ from the standard. Some it rounds
  otherwise still, 3/4-10 UNC 2A for one, so where both sides have the same thread its radius may differ by
  0.01 mm, and the faces next to it by what that moves them.
- So a screw and its nut overlap by a tube, and Fusion counts that as interference. `ma interference` lists it under
  `threads` if the thread and the axis are the same and the tube is all they have in common. It may go on past the
  end of a thread for less than a turn, for the chamfer there, but not into the bottom of a hole. A thread is on faces,
  and only gets shorter: every step keeps where the threads and their copies are (`ThreadPlace`), so what a later
  feature makes is plain, however wide. Fusion only tells which faces a thread is on. There a copy is known by its
  diameter, if all threads with that are the same, and a thread does not count once something later may have made an end
  of it anew. Better an overlap too many than a clash that is called a thread.
- A tapped hole that is not told how long its thread is gets 10 mm of it, below its counterbore or countersink.
  Its thread counts along with the others, `Hole1-Thread1`, and it uses up two more numbers of dimensions (`d1`,
  `d2`) than a plain one, also when the thread goes all the way.
- A construction plane with an offset, an angle or a place on a path uses up two numbers of dimensions, the second
  for an `ExtraOffset` that is zero. A point on a path uses up one. A mirror uses up two as well. A rectangular
  pattern uses up four, also with one row: `countU`, `CountV`, `uSpaceDistance`, `vSpaceDistance`.
- Fusion numbers every kind in each component on its own. Mahito does so with axes and points, and counts all
  others through the document, as one from before those has to give its next feature the name it always did.
- A new body is made of what its component was given last, and not of what the others in it are; a piece, and
  a copy that a pattern or mirror makes of a body or a feature, of what their source is made of when it comes.
  Fusion knows a copy by its source and its place in the pattern, counted from the original, so it keeps its
  material when a count changes. One that went is new when it comes back. A join that only meets nothing as a
  copy makes a body of what the component was given.
  What is joined or combined stays what the older body or the target was, and what went into it is what it
  was once that is suppressed. `component.material` goes to every body in it, all the way down, also to
  those with one of their own, but reading it only tells of the first body. It does not reach bodies that
  are suppressed or come after the marker.
- Two materials of one design can have the same name, one from a library and one made there, and a density
  can be zero or less. Mahito has every name once, and refuses such a density.
- `threadFeatures.add` goes by the `isRightHanded` of its input and not by that of the `ThreadInfo`. A tapped
  hole goes by the info.
- Of a countersink the diameter is numbered before the angle: `CSDiameter`, then `CSAngle`.
- The bodies of a join, cut or intersection (`participantBodies`) are those it was given, or chosen when it is
  added: those it changes then. A join takes a body it only touches too, a cut or intersection does not, and a
  body that is suppressed is on no list. The list then stands, for a depth that grows and for bodies put in
  before it later, and a document always has it. One of an earlier Mahito can be without: then a feature takes
  all it meets. The list can only be asked for with the timeline rolled to before the feature (a hole says `Didn't
  roll editing feature back`), and does not tell whether it was given or chosen.
- A piece cut off a listed body is still that body, also when an earlier feature only splits it after the list
  was made. One that was a body of its own by then is not, nor are its pieces. A listed piece that is not cut
  off this time, its split shallower, suppressed or deleted, stands for the body it was cut from, for as long
  as that lasts. One that something else took away is gone.
- A join that met nothing has an empty list, and stays a body of its own whatever it reaches later. Fusion
  takes an empty list from a script for none, and chooses. So `push` sends such a join as it is while it
  touches nothing, and as a new body once it does.
- A feature is suppressed along with what it is made on or a body on its list, and says so as if it were by
  hand. Its list then reads empty. Turned on it brings the others back, and they stay when it is turned off
  again, so `pull` suppresses them again before it reads on. The document cannot name what is not there now, so
  such a cut loses its list, a fillet is left out, and `pull` says so.
- The copies of a pattern or mirror keep to the list of the original, and take no body that was added after it.
  A listed body that is copied along has its copy in its place.
- A fillet, chamfer, shell or combine has nothing of its own to repeat: it is done again on the copy of what it
  works on, so that has to be repeated too. Fusion lets a combine alone do nothing, and Mahito refuses it. A fillet
  or chamfer takes the edge that goes through the middle of where the original's would be, and all of it, also if it
  is longer. Of a pattern or mirror a copy has what that added, and not its original.
- A pattern of a component places more of the same one: numbered on, turned along in a circle, and grounded to their
  parent as the original was then, whatever that is given later, which Mahito refuses. Of several there is one of
  each at the first place, then at the next. Deleting a copy deletes the pattern. A joint moves a copy alone, and an
  original that is moved or joined later leaves its copies where they are. Mahito refuses to move it, as a document
  does not say what came first. After a count that went down and up again Fusion numbers on, `:5` where Mahito has
  `:3` again, as a push would make it. A mirror makes a new component, which Mahito refuses.
- Copies of new bodies that touch each other stay bodies of their own. Up to 0.1.3 they were one, so a document
  says which patterns have such copies (`touching`). In one that does not, what names a body of that pattern has
  lost it, and is listed in `issues`: it could mean another now.
- Where all of an end of one body is joined to all of an end of another, the round edge between them runs as it did on
  the one that was there first, and those at the new end run as they did on the other.
- The round edges of a mirrored feature run as those of the first do in the mirror. A joint on one looks the way
  it runs, so it stands as in the mirror too.
- The x axis of a joint on a face or a round edge follows from the way z that it looks: Z if z lies along X, X if z
  is square to X, and otherwise X laid into the plane and turned round.
- A joint takes its steps in one order, from the frame of its second part: motion, offset, angle, flip. So the
  offset turns along with the motion.
- The angle a joint is driven to (`rotationValue`) is rounded to a tenth of a degree, half away from zero: 0.5 becomes
  28.6 degrees. How far it slides, its `offset` and its `angle` are not. An older document keeps the angle it has.
- Driving a joint in a chain that nothing holds moves its first part, with all that hangs on that, also what was joined
  to it later. The side of the second stays, unless only the first is held, by a part that is grounded or by any pin
  that is on, whenever that was set. Mahito takes the joints in their order, with the pins that are on at the end. When
  that would move what Fusion leaves, as when a part is pinned once it was driven, the chain starts elsewhere, in
  `transform`. A joint of up to 0.1.4 (one without `carries`) leaves the part where it is that all others went to, also
  among newer ones, and moves the side without it, unless one side is held. Then `push` has the chain start elsewhere, to
  come to the same place.
  What Fusion does with a loop of joints that is driven is only known where something grounded and no pin holds it:
  `push` says so of any other, and drives the other joints of such a chain as in any.
- Driving a joint does nothing when both its sides are held, and its value stays. If what is between two parts that are
  held can move along another joint, it does, and the value of that one changes. One that turns is then told from 0 to a
  whole turn, the one time that Fusion was asked. Not so if a joint with a warning is on
  the chain. Where more than one joint can give way, Mahito refuses. So it does if a part hangs on what moves, further
  on than where the driven joint is: that came along or stayed. `push` drives with every pin there, so it says so if a
  joint between two pins was driven before that.
- The first part of a joint goes to the second, with all that is joined to it. If it is grounded, the second comes
  to it. If neither can move, the joint is there with a warning, the one issue that a new feature may have, and
  driving it does nothing.
- A joint with a warning still ties its parts: one that is let go moves there first when it is the first part of a
  next joint. Fusion also moves it when it works the joint out again, as after a change of an earlier parameter.
  That goes by the history and not by the design, so Mahito leaves the part where a new build in order has it.
- A pin (`isGrounded`) is a step in the timeline: only joints made after it heed it. So is letting go. In the timeline
  both show as the occurrence they are about. Only parts in the root can be pinned. `isGroundToParent` is no step, so
  it counts for every joint. Seen from the root a part inside another reads as not pinned.
  `design.snapshots.revertPendingSnapshot()` undoes what joints were driven to, and takes off each pin that was set
  since. So `push` undoes the driving before it sets a pin, and drives again after it.
- No joint is added whose first part is pinned. One that gets such a pin before it, with the timeline rolled back, is
  no different from others: the pinned part stays and the other one comes to it. The value it was driven to is gone.
- The first part in every component is grounded to it, unless it is a copy: that is grounded if its source is at that
  moment. Grounding a part that was moved puts it back to where it was placed.
- `addExistingComponent` with an identity matrix puts the copy where the first one is, seen from the root, and not in
  the origin. Any other matrix M counts as it is in the root only. In a component the copy gets `W⁻¹·S·W·S⁻¹·M`, where
  W is where the component is and S where the first one is, both seen from the root. The first is not the oldest, but
  the one that is met first from the root down, each with all that is in it before the next. A document has the place
  that comes of it, and `ma push` works out the matrix for that.
- `initialTransform` is set as seen from the root. A part that a feature made has it, and it cannot be set there.
- Rolling the timeline back undoes what joints were driven to, and so does `computeAll`. In Mahito they stay as they are.
- A joint, sketch or part that is added puts the parts back to where they were before any joint was driven. The values
  stay, and once the script is done Fusion works out the places from them: of a loose chain of sliders the third part
  stayed in place then, and not the first. So `push` undoes them at the end and drives all joints anew in their order.
- When the timeline goes on over an unfold, or that is suppressed, `getPhysicalProperties` still tells of a body what
  it told before, if it was asked then. `volume` and the box are right. By way of the start of the timeline it forgets.
- A closed group of the timeline is one step, for `count`, `markerPosition` and the `index` of what comes after it, and
  what is in it has no `index`. An open one has none itself. Taking a run back closes no group that it opened,
  and opens one in which it turned a step on. Fusion's own STEP import makes a closed one.
- The axes of a sketch on a face depend on how the face was made. The sides of an extrusion have y the way it
  was extruded, also where they are walls of a cut: each of its two sides has its own, but a wall that goes
  straight on through both has the normal. From a slanted start it is square to that. An end in the plane of the
  profile, or where an offset starts, has the y of the profile's sketch, and so has the far end of a taper over a
  distance. At the ends of a revolution that y has turned along. Most others, with all that lie on or go up to a
  face or a plane, have Y upwards, or X if they look within 30 degrees of Y, and so has all of a loft, its ends too.
  A mirrored or patterned face takes its axes along. The kernel's `Face::up` holds that direction.
- Where no rule fits what Fusion does, or nobody asked, `Face::up` is `UNKNOWN` and a sketch or a plane there is
  refused: the sides of what starts at a round face or goes two ways from a slanted one, and the level end of a taper
  that starts at something or goes up to it.
- The axis of a round face runs the way its side was extruded. It is refused for an extrusion that starts at a
  face, or has two sides of which the first is below zero or one goes up to something. Which way an edge runs is only
  known of the plain ways to extrude and revolve. Of an extrusion that goes both ways one upright edge runs down
  and the others up, so those are refused.
- They are settled when the sketch is made. If the face only slides later, or looks the other way, x stays. If
  it turns, the sketch gets the axes of a new one, or the opposite, whichever is nearer in y, and its origin
  jumps to the middle of the face. It does not go back when the face does. So a document holds the axes of
  each sketch on a face. One from before that has none, on a face and on a plane parallel to one, and keeps
  the axes Mahito gave it then.
- The lines that a face brings into a sketch, as the outline of a new one on it or with `project(face)`, run round it
  with the face on their left, seen from outside. When it comes to look the other way they turn round, and what
  was drawn from the start of one goes along to its other corner. So do a row, a turn and a plane that go by such a
  line: they go the other way. A line that is projected from an edge runs as the edge does then, and keeps its ends
  when the edge turns. A document says which face a curve came with (`face`). One from before does not, and all its
  lines keep their ends. `push` projects the face as often as it was, and deletes what is not in the sketch. A curve
  whose face is gone, or has its edge no more, goes on as one of the edge. The point where a line meets an arc goes by
  the same rule, with the curve that begins there.
- What is measured from such a line stays where it is in the sketch when the line turns round, though it is on its other
  side then: an offset, and an angle. A profile with such a line goes by its outer loop first, so a ring round the
  outline stays the ring. Half a circle on an edge has the circle round it on both sides, and becomes the other half. A
  triangle that is drawn from the ends of such a line stays along it, closed by what is drawn from its ends then.
- When the sketch itself turns over, Fusion has what was drawn from the start of the second line at another corner than
  this says, and that changes the shapes next to it. Why is not known. So of the profiles between an outline and lines
  from its corners only those are made then that have none of that line and are as large as before (`hung`).
- When a groove leaves two pieces of a face, the outline goes on with the one that its first line begins on. Its lines
  there end at the groove, a line whose edge is on the other piece goes along the groove between them (`stands_in`), and
  what hangs on its corners goes along. Fusion has that line on its own edge still, with new lines for the other piece
  and the groove. So what goes by the line itself is refused then, and so is a face that comes apart in any other way.
- Mahito's own rule, not measured: outlines that have a corner in common do not turn round, as the corner would have to
  be in two places, and neither does one with a line deleted. Where the corner comes apart, each has a point of its own
  there until they meet again. All of this follows from the bodies alone, so that a sketch is the same whatever
  happened in between. `outlines.js` tries that with random blocks.
- An outline has one line along a side of several (`joined`). Its curves keep the names they came with. While those
  have come apart or together since, nothing is made with the outline (`regrouped`), as what Fusion has then is not
  known, and a sketch with something on it is refused.
- The middle of a face, for that and for a joint, is that of a box in the axes of a sketch on it. The box is round
  the control points of the edges, each piece of a B-spline and each quarter turn of an arc with its own. Those
  of an arc are outside it, so the middle is a little off, and those of a hole do not count. Where an edge without a
  formula can reach furthest, Fusion's points are not known, and it is refused. An older joint without `centred` stays
  where Mahito had it, and a push says so if that is elsewhere. Only where it is a document needs the fifth format.
- A face that turns nearly right over can leave its sketch the other way round. That was seen at 167 and 170
  degrees, not up to 120, with nothing measured between those, and it depends on the turns on the way. So over
  160 degrees such a sketch is refused, unless its y stays as it was, as on an upright side that turns about Z.
  It keeps the axes it had, and when the face comes back it lies as if that had never turned.
- A sketch on a construction plane has y along Y where the plane is square to X or Z, and along -Z where it is
  square to Y. On any other plane x is the `uDirection` of the plane. If the plane tilts later, the sketch
  keeps its y as well as it can, so going back does not always bring back its first axes: these are held too.
- Its origin is that of the component, dropped onto the plane, but on a plane across a curve it is the place
  on the curve, and goes along it with the plane. There x is the `uDirection` whichever way the plane looks.
- What hangs on a sketch point that `move` moves stays behind in Fusion until all is computed. In Mahito it goes
  along at once.
- In the plane of its sketch an edge of an extrusion, a partial revolve, a sweep or a base flange runs as its curve
  was drawn: a line from its start to its end, an arc to the left, a spline from its first point to its last, and the
  other way once a line of an outline has turned round. An ellipse goes round away from the third point it was drawn
  with, and an arc of one the way from its first axis to its second, or each the other way where that second axis is
  the longer. What a body brings goes to the left if it is round. An edge does so whatever is cut from the body or
  joined to it later, and turns along in a copy or a mirror. The edges of a hole run round it with the body on their
  left, however they were drawn: on their right in an extrusion that goes up with a taper, and in a sweep that sets
  off the way the sketch looks, unless its path is of one piece, or of lines only with right angles between them or
  with nothing round in the profile. At the other
  end all go round the outside, also where that is in the plane of the sketch again, as after half a turn, and is
  one face with the start because of what was joined to it. The edges of a cut have no such rule, nor do those of
  an intersection in a plane that the body it is made with ends in: they keep to that body. Of the edges a shell
  makes inside, arcs and circles run as those outside that they are the wall's thickness from. Straight ones always
  go one way in Fusion, and in Mahito they run as those outside too, which is the same over a side that was drawn
  clockwise. The edge round a boss that is joined onto a face does not go by how the boss was drawn, but runs with
  that face on its left.
- An offset start and an end up to something change nothing of that. What starts at a face or a plane has all its
  edges there go round that start. Tapers to both sides leave their edges in the plane of the sketch as they were
  drawn, and those of its holes as in a taper up if the first side leans. With both ends on one side of the sketch
  each goes round the way it is reached from there.
- Of a thin wall the sides along the drawn curves run as in any other extrusion. Of those beside them arcs go to the
  left and lines against the outline, where it starts and at the upper end if it does not lean. Along curves that do
  not close the edges go from the first curve that was picked to the second, and the short ones from the left of that
  to its right, but for the drawn ones at the start of a wall to one side.
- The edge on the axis of a partial revolve, where its two ends meet, runs as its line was drawn as well, also if the
  revolve goes both ways, but round the start if it goes up to something.
- Which of the two an edge is, is settled when the feature is made: a circle that was a hole then and comes over the
  rim later still runs as a hole, and one from the rim that becomes a hole as it was drawn. A push or a pull makes the
  feature anew, so there it can run the other way. Of a feature from several profiles that touch, Mahito does not
  know what a curve on the rim was drawn as once it is a hole.
- A document of up to 0.1.4 keeps its edges the way they ran there, for its joints, patterns and planes to stay.
- `push` looks which way each edge that something is on runs in Fusion. If that is the other, as of many in a document
  of up to 0.1.4 and of a few in any other, it turns the angle or distance of a pattern on it round, and flips a joint
  or turns its offset, angle and motion round, for all to come to the same place.
- What has no rule we know runs by its faces in Mahito, and can differ. Of an extrusion to both sides and of a
  revolution both ways Fusion turns an edge of each outline round, and Mahito does so for the round one of such a
  revolution, along the inner arc of a rectangle. Of a thin wall the edges at some corners beside the drawn curves
  are turned round too, and most of one with two thicknesses. A side of lines that were drawn against each other goes
  either way. In a sweep the edges across a joint of its path have the later piece on their left in Fusion, but
  for ellipses at a slanted corner, and in Mahito some go the other way. A few also differ where something is
  joined below the sketch, and the straight ones inside a shell at the far end.
- A plane at an angle contains its line, also when that slants to the plane it is measured from.
- An angle given as a number is rounded to 0.1 degree, and one given as text is not. `push` sends text.
- Two planes that cross have two planes halfway. Fusion takes the one between the normal of the first and the
  opposite of the second, so the order of the two counts.
- A tangent plane at angle 0 touches on the side to which the zero direction of the cylinder points: for a
  circle the x of its sketch, for an arc its first end, and on a copy turned or mirrored with it. If that is
  square to the plane, it is the side that looks at the plane.
- A plane at an angle about a round face counts from X, Y or Z, whichever the axis goes along least, and from
  the last of two that are square to it. The plane that Fusion wants for it does not count, nor can it be read.
- What is square to a round face at a point looks the way the face does: out of a pin, and into a bore. A mirror
  turns the axis of an extruded wall over.
- The axis of a tapered extrusion points where it was extruded to, whichever end is the narrower, that of a revolved
  cone goes with the revolution, and that of the tip of a hole into the hole. A circular pattern about a round face
  turns by its axis. That of a chamfer round an end of a hole looks out of that end. Round an end of a rod it has the
  rod's way, but where the rod goes down from its sketch it looks out of the end there. About others, as of what was
  mirrored twice, a part of a turn is `NEEDS_FUSION`, unless a pull has read that it goes Mahito's way. A pattern of
  up to 0.1.4 turns away from the tip of a cone, and about a mirrored face the other way. A push of one has its angle
  below zero, or says that it does not know.
- The high and the low end of a thread stay where they are in a mirror, though it turns the axis of the face over. The
  first parameter of the face still runs to the high end then, and the second about the axis by the right hand.
- A round edge is an axis for a pattern, but not for a revolve.
- When a corner is cut away, a point on it goes to the nearest corner that the same faces meet in, even if
  another point is there, and returns with its own.
- With a second direction, also for one row, both directions of a rectangular pattern go away from where their
  lines, taken as endless, come nearest to each other: to the farther end, however they were drawn. Crossed just
  halfway a line goes as it was drawn, and an edge is `NEEDS_FUSION`. An axis always goes its own way, and so do
  lines that are parallel. A round face or edge is no axis of a row.
- Alone, a row goes along a line as it was drawn, and along an edge as its first coedge runs. On a sketch of
  lines that is extruded up, and seen from there, that is counterclockwise at the start and clockwise at the
  end; on one that is extruded down it is counterclockwise at both. Edges between two sides go away from the
  sketch, but for one at a corner that depends on the order the lines were drawn in: it is known if all were
  drawn the same way round, and none is an arc. An edge keeps that way as long as it is whole, whatever happens
  to the rest of its body: 13 kinds of fillets, chamfers, shells, joins and cuts were measured. On other edges,
  as of an extrusion to both sides, with a taper or of a profile with a hole, it is `NEEDS_FUSION`, also when an
  edge becomes one by a later change, unless a pull has read which way it goes. That counts, also where the rule
  says otherwise, and only where both say the same the rule goes on from there. It is kept as which face is on
  the left of the edge, so that it turns along with the body. Between other faces the edge is `NEEDS_FUSION`. In
  a document from before that, lines and edges go as they are drawn. A push of one turns the distance round, or
  says that it does not know. What else is made with the name of that distance keeps its meaning: the name goes
  to a parameter.
- A component of `addNewSheetMetalComponent` has a copy of the library's rule `Steel (mm)`, which trims two bends
  that meet. Any other has none until its first flange brings one called `Steel`, which gives them a round
  relief, and uses up a number of dimensions. Rules can share a name, so a component names its rule by id. In a
  rule `Thickness` is its own, a bare number is in the rule's unit, and a change rebuilds what goes by it.
  A design without rules still has the list of them, and everything that list is asked fails.
- Flanges and hems are numbered together, `BaseFlange1`, `EdgeFlange2`, `Hem3`, and the gap of a hem before its
  length. A mirrored or patterned copy of sheet metal is sheet metal, and so is each piece a cut leaves of it.
- A base flange goes into the active component, whichever component's `flangeFeatures` made it. Mahito
  refuses the two to differ.
- A sketch on sheet metal has the axes of a new one on a face with the same normal, but for these. The sides of a
  base or contour flange have y the way it was swept, as those of an extrusion. On a wall or a hem, y is that of a
  new sketch on the sheet it goes on from, turned along with the bend, and on its edges it points from the inner side
  to the outer. The faces that a flange cuts into its sheet were not measured, so Mahito makes no sketch or
  construction plane there.
- An edge flange bends to the side of the edge that was picked. The faces of its bend and wall stay apart from
  those of the plate, also where they are level. Walls of one feature that meet in a corner end where their
  inner faces would, less half the rule's gap; walls of later features do not look for each other. What the
  corner reliefs `round`, `tear` and the welds leave on the bends is free-form, so Mahito refuses those.
- Beside a flange that takes part of its edge there is a slot. What is left between that and the end of the edge
  goes too if it is no wider than the rule's remnant. Past the end of the edge only the wall goes on: the bend
  ends with the edge, and the relief is cut out of the wall, over all of what is past it. From where that is as
  wide as the remnant beside a straight relief, the wall comes down again there.
- The first end of an edge is where it starts with the sheet on its left, seen from the side that was picked. For
  the lower edge of a plate without holes it is as for the upper one. We know it for the edges of a plate only.
- Edges of a flange run from the tip to its foot on the picked side, and back on the other. A contour's run along
  its lines. `parity` compares the directions of arcs, and faces carry a rank and a run for them.
- A contour flange is always a new body, with side one to the right of its lines and the radius on the inside of
  each bend, whichever side it is on. In lines that were drawn both ways the side follows no rule we know, and
  lines that only end in the same place, without sharing the point, make a flange without a body.
- The lengths of a hem run from the outermost point of its bend back to its tip, and the rule's radius is not
  used. A flat hem still has 0.01 mm inside. A roll that comes round into the sheet melts into it: refused.
- From after an edge flange, a hem or an unfold Fusion tells other edges and faces than it was made on, without a
  word. Of an unfolded bend it tells both sides. Along which lines a contour flange goes it never tells.
- An unfolded bend of angle `A` is `A (R + K T)` long, and the faces of the flat sheet stay apart. What is cut
  there bends by the same: `u` past the start of the bend is at the angle `u / (R + K T)`. A round or slanted cut
  in a bend becomes free-form, so Mahito refuses it. A refold brings back the very same shape in the same place. But
  unless both faces of each bend were listed, Fusion can show the part on its other side until `computeAll`, and a
  cut made before that misses it for good. A push and a pull compute first. A
  component has one unfolded body at a time: until that is refolded, an unfold of it or of another body fails. A
  sketch on a part that was unfolded has other axes, also after the refold. So Mahito makes none there, nor a
  construction plane, nor anything that goes by which way an edge or the axis of a round face runs.
- A flat pattern has one face on each side, however many bends there are, with the longest straight edge along x
  from the origin. Bends are lines in the middle of what they take up.
- A row to both sides has one more on the way it goes if its number is even, a circle one more on the other side.
  The whole length of such a row is that to one side. Numbers are rounded, and a 0 in either direction is the
  original alone. A circle goes round by at most 360 degrees and more than none, and fails when its angle comes to
  another. One that had such an angle before Mahito looked keeps its shape: the document tells the others
  (`impossible`).
- A copy that is left out of a pattern is kept by its place in it, so it is the same one when the pattern grows,
  and the others keep their names. One that comes back is a new body with the next name. `suppressedElementsIds`
  counts from the lowest place, so in a pattern to both sides from the far end, and in a circle from the original.
  It can only be set from just before the pattern, and for a row that throws "not yet implemented" and works.
- With `isCombine` a mirror makes each body one with its own image, under its own name. A body that does not become
  one with its image has it beside it, with a warning. One that only touches it in a point or along an edge does
  become one in Fusion, and Mahito refuses that.
- A copy of a feature is that feature made anew where it comes. Fusion can also move what the original made
  (`Identical`, `Optimized`): that differs wherever the material does, and Mahito refuses it.
- Along a path a copy moves as the path does from where it begins, and past an end straight on. A closed path begins
  at its point nearest to the middle of what is repeated. An open one begins where its curves were drawn from, also
  for what is nearer to its end. Arcs were drawn counterclockwise, but for those of an SVG file, and an edge goes
  from its start to its end. Where that is not known it is `NEEDS_FUSION`, as are curves drawn against each other,
  several edges and round edges.
- What `patternElements[].transform` says of a copy along an open path is not where its body is, once the original
  is nearer to the end of the path: that has the copies go the other way. Nothing in Mahito goes by it.
- The distance that such a pattern is made with Fusion rounds, to 6.667 mm for `20 mm / 3`, and it keeps no
  expression. Set afterwards it stays as it is, which `push` does.
- Turned with the path, a copy first turns about the point of the path that is nearest to that middle, from the way
  the path goes there and not from the way it sets out. Just on a corner it has not turned yet, nor when it goes
  back to where a closed path begins. After going all the way round to a corner there only the last digit tells in
  Fusion whether it has turned, so that is `NEEDS_FUSION`. Past an end of an arc it turns as the arc does at its
  nearest point. That middle is that of one box round all of what is repeated, and of a feature its whole tool
  counts, also beside the material. Of a part it is another point, which is not known.
- To both sides, the first copy goes back. A `startPoint` but 0 lays the copies out backwards in Fusion, and Mahito
  refuses it. On a closed path it reads where that begins, with what it was given on top, so a pull looks where the
  copies are. A flipped one Fusion refuses itself, as it does a distance below zero and fewer than two, though the
  number can become 1 or 0 afterwards, which leaves the original alone.
- `10 mm^2` are ten square millimetres, `-2^2` is 4, and `floor` rounds in the unit its value is written in.

## Inside Fusion

**The engine is in Fusion's own process**, as a Python extension module, so that a call into the API is
a call and not a round trip: a property costs about 5 µs. It must not link a Python of its own;
`scripts/build.sh` checks that. Python's lock is held only during calls into Fusion, so the add-in can
answer `status` and `BUSY` while a script computes.

**Requests reach the main thread** through a custom event, the one way Fusion allows. A look at the
design takes 20 to 40 ms from the command line, a change 25 to 200 ms.

**A script runs inside one command**, in the `execute` handler of a hidden one the add-in registers.
Everything it changes is then one entry in the undo history. Setting `executeFailed` makes Fusion put
the design back before the call returns, which is both the rollback of a script that failed and the
whole of a probe. The command is started with the text command `Commands.Start <id>`, which runs it to
its end; the documented `CommandDefinition.execute` only queues it, for a second or more.

**Four manufacturing steps are commands**, because a script cannot do them. A document has no CAM data
until the Manufacture workspace has been opened on it. Toolpaths compute after a command has ended, and
starting them inside one discards the ones there are. Posting goes through an NC program made in a
command that is then thrown away: the file stays, the document gains nothing.

**A picture of toolpaths changes the workspace.** Fusion draws them only in the Manufacture workspace,
and only those of operations that are selected; for a setup that is selected it draws none. Each
workspace has a viewport of its own, so the script asks for it after the change. The script puts the
workspace and the camera back itself, because a command that is taken back brings back the design only.
The add-in does it for the selection, after the command.

**A session's name is kept in its document**, as an attribute, so that it is found again after a
restart. Such an attribute is not in the undo history, and an archive has it too. The add-in goes by
the document it holds for a session, and finds one by its name only when it holds none that is open.
`status`, and giving or closing a session, read the names on every open document. A restored snapshot
is a copy, so the names are taken off it.

**One file is Python, because Fusion loads an add-in as one**: `addin/Mahito/Mahito.py`. It passes on
Fusion's `run` and `stop`. Events, commands and which document is meant are in the module
(`crates/mahito-fusion/src/addin.rs`), which makes the classes that Fusion's events want at run time.

## Tests without Fusion

`scripts/test.sh` runs the modeller against the recorded shapes and on random parts, of which it checks
what is true of any, the real `ma` against real files, and the real add-in, driven by the real `ma` over
its port, on a stand-in for Fusion in `crates/mahito-fusion/src/tests`. That one needs a Python on the
machine, as Fusion's API is Python's. The stand-in has Fusion's shape where the add-in touches it: events,
commands that roll back, undo, documents with their attributes, toolpaths and posts. What Fusion itself
does is only ever settled with Fusion.

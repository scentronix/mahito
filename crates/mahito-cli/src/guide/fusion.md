# With Fusion

`ma fusion <command>` works on the design that is open in Autodesk Fusion, on the person's own
screen: `run`, `inspect`, `measure`, `interference`, `clearance`, `preview`, `export`, `describe`,
`undo` and `redo` as for a document, and a few more. Over MCP that is `"in": "fusion"`.

It needs Mahito's add-in: `ma install` puts it where Fusion looks, and Fusion starts it with itself.
`ma fusion status` says whether it can be reached, what is open and whether it is busy.

## A design there and back

```
ma push                      # rebuilds the document in Fusion, then compares the two
ma verify                    # compares them again later
ma pull                      # reads the design in front in Fusion into the document
```

`push` opens a new design and makes everything again with Fusion's own features: the timeline has the
same sketches, features, components and joints, with the same names and expressions. A person can
change a parameter there and the design follows. It then measures every body and face on both sides
and says whether they are the `same`. The person's other documents are not touched, and nothing is
saved: that is up to them. Pushing again opens another new design, and takes the session's name off
the last one, which marks that one as changed. What was added to it by hand is only in the document
after `ma pull`, so pull before you go on. A document with an error among its `issues` is not pushed.
Sheet metal needs `ma push --sheet-metal`.

`pull` reads a design feature by feature, also one that was never Mahito's. It goes into the document
it was pushed from, as one step for `ma undo`; into the one named with `-d`; or into a new one. If
the design has something Mahito's own modeller does not have (a rib, a body with a spline in its
profile), or a contour flange whose lines are in no sketch or in several, it is refused with a list, and
the design can only be worked on in Fusion. What the person changed by hand and Mahito can represent
comes along.

A pull does not take your own work away. If there is something in the document that is not as it was
last pushed or pulled, whichever way the document was named, or if what Mahito makes of the design is
not the `same`, it stops with `WOULD_OVERWRITE` and the document stays as it is. The answer says what
is known: the steps since, or the differences. Then pull into another document with `-d`, or go ahead
with `ma pull --overwrite`. It stops too if the document was found by the design's name alone, as with
every new design that is called `Untitled`, and was not pulled from this design before.

Fusion's own archive (`.f3d`) and formats such as IGES come from Fusion: `ma push`, then
`ma fusion export out/plate.f3d`. Without Fusion at hand, `ma export out/plate.step` has the exact
shapes without the history.

## Working in Fusion directly

- **Each run is one step** in Fusion's own undo history, and one that fails is rolled back. That
  history is shared with the person: `ma fusion undo` takes back whatever came last, theirs included.
- **Sessions** pin a name to a document. Without one, commands go to whatever is in front, which
  changes when the person clicks another tab. `ma fusion session new bracket` opens an empty design,
  `ma fusion session attach bracket` takes the one in front; then `-s bracket`.
  The name is written on the document, which marks it as changed. So a session is there again after a
  restart of Fusion, once its document is open again, if that was saved after it got the name. An
  unsaved document is gone then, and its session with it. A name that moves or is closed is only taken
  off documents that are open, and for good only once they are saved. A copy that a person makes in
  Fusion has the names too. A session stays with its document while that is open. Otherwise, as after a
  restart, `ma` asks which one it is if two open documents have the name.
- **`BUSY`** means that another command is running, **`USER_BUSY`** that the person is in the middle
  of one. Both can be tried again; nothing was changed.
- **Snapshots** before anything long: `ma fusion snapshot save before-fillets` keeps a copy on this
  machine, `ma fusion snapshot restore before-fillets` opens it as a new document.
- **All of the API** is there, not only the part Mahito's own modeller has. `ma fusion describe loft`
  searches the API of the Fusion that is running.
- **A rectangular pattern of one row** needs `input.quantityTwo = value("1")` there. Without it Fusion makes
  three rows on top of each other, where Mahito makes one.
- **Copies left out of a pattern**: `suppressedElementsIds = [1, 6]` on the feature, rolled back to just before
  it. In Fusion that throws "API Function not yet implemented" and works all the same: catch it.
- **`--no-atomic`** runs a script outside Fusion's undo, for what a command cannot hold, such as
  opening documents. Then nothing is taken back if it fails.

## A Fusion on another machine

The add-in listens on its own machine only, and wants a token it writes to `~/.mahito/endpoint.json`.
To reach it from elsewhere, forward the port over SSH and set `MAHITO_HOST`, `MAHITO_PORT` and
`MAHITO_TOKEN`. In `~/.mahito/config.json` on Fusion's machine, `port` and `token` make both stay the
same, `allow_ceiling` limits what `--allow` can grant, and `project_ceiling` names the folder that
projects have to be in. Files are written on that machine then, in `~/.mahito/files`.

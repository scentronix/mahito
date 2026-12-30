# Design notes

Why Mahito is built the way it is. The measurements are from Fusion 2707.1.38 on macOS (Apple
silicon), bundled Python 3.14.

## The script engine runs inside Fusion

The engine is a Rust library compiled as a Python extension module (`_mahito`) and loaded by the
add-in into Fusion's own interpreter. Fusion's code-signing entitlements allow it
(`disable-library-validation`), and a script's call into Fusion is then a direct Python call with
no process hop.

- One property read through the engine costs about 9 µs, against about 1.7 µs for the same read
  in Python. A script that makes thousands of calls still finishes in tens of milliseconds.
- The module must not link a Python of its own (`PYO3_BUILD_EXTENSION_MODULE=1`), or Fusion gets
  a second interpreter. `scripts/build.sh` checks for that.
- The engine holds Python's lock only during calls into Fusion and lets it go while the script
  computes, so the add-in's network thread can answer `status` and `BUSY` meanwhile.

The alternative, a helper process talking to the add-in, would have paid a round trip per API
call, and Fusion only delivers work to its main thread about five times a second (below).

## Reaching Fusion's main thread

Fusion's API is only safe on its main thread. The add-in's socket thread fires a custom event,
which Fusion delivers there.

- Fusion delivers custom events on a tick of about 200 ms. That is the floor for one command's
  latency, and the reason a script is the unit of work rather than a single API call: a run costs
  one tick however many calls it makes.
- `adsk.doEvents()` does not deliver them sooner.

## One script, one undo step

A script runs inside the `execute` handler of a hidden command the add-in registers.

- Everything the handler changes is one entry in Fusion's undo history.
- Setting `executeFailed` in the handler makes Fusion restore the design before the call returns.
  That is the rollback for a failed script, and the whole of a probe run: the script runs to the
  end, its result is read, and the command is failed on purpose.
- The command is started with the text command `Commands.Start <id>`, which runs it to completion
  synchronously (30 to 100 ms for a small edit). The documented `CommandDefinition.execute()` only
  queues the command, for one to several seconds.
- A failed command shows a small note in Fusion and no dialog.

## The mirror

Nothing about Fusion's API is written down in Mahito. When an object first enters a script, the
engine reflects its class (properties, methods, constants, and the classes it inherits from) out
of the running Fusion and builds a JavaScript prototype for it.

- About 550 of the API's methods have several C++ signatures and are declared `(*args)` in
  Python. Their parameter names are read from the docstring, where each has a `name : ...` line.
- Fusion hands out a new Python object every time an entity is fetched, and comparing identities
  is not reliable, so two references to one entity are different JavaScript objects with an
  `equals` method.
- A name that does not exist is an error naming the closest ones. Guessed names are the most
  common mistake an agent makes against an API this size.

## Sessions

The default session is whatever document is in front. A named session is pinned to one document
and brings it to the front when used, because Fusion's commands and viewport belong to the active
document. Sessions live in the add-in's memory and end with it.

## Snapshots

A snapshot is a Fusion archive (f3d, timeline included) under the project folder's
`.mahito/snapshots`, with an index beside it. Restoring imports it as a new, unsaved document.
Nothing touches the cloud and nothing is overwritten, which is why neither needs a capability.

## Manufacturing

CAM changes made through the API behave like design changes: inside a command they roll back
with it, and they are one undo step (measured: a setup with an operation, then a throwing
script, a probe run and an undo). So scripts build setups and operations with no special
handling. Three things do need commands:

- **The CAM product does not exist** until the Manufacture workspace has been opened on the
  document; `products.itemByProductType("CAMProductType")` raises until then. `cam.enable`
  activates that workspace (about 0.4 s) and returns to the one that was active.
- **Toolpaths compute asynchronously.** Started from inside a command they never finish, and the
  valid toolpaths there were are lost, so `generateToolpath` is refused in scripts. `cam.generate`
  starts them outside any command and turns Fusion's event loop until they land. The future's
  `isGenerationCompleted` is not the end: it turns true while later operations are still
  pending, so the wait also watches each operation's `isGenerating`.
- **Posting** goes through an NC program created inside a command that is then discarded: the
  file stays, the document gains nothing. Post processors are taken from Fusion's library
  (474 of them here) by name; no local copy is made.

## Lists

Where the API has no collection class it returns a SWIG vector (`allJoints`, a tool query's
results): `len()` and indexing, no `count` or `item`. The engine hands those to scripts as
arrays; the add-in's own readers accept both shapes.

## What one command costs

Measured through the `ma` binary: `status` and `inspect` about 0.2 s, a small modelling script
0.2 to 0.4 s, a preview 0.2 to 0.6 s. Nearly all of it is the wait for Fusion's tick.

## Testing without Fusion

`fake/adsk` is hand-written and shaped like Fusion's generated Python: properties attached after
the class, `cast` as a lambda, strict argument types, events, commands, undo. It models a few
dozen classes. The suites in `tests/` run the real engine and the real add-in, over the real
socket, against it. Anything about Fusion's actual behaviour (timing, rollback, what a call
accepts) is only ever established against Fusion itself; the probes used for that are in
`spike/probes`.

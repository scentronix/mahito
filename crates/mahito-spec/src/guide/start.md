# Mahito

Mahito lets an agent work in Autodesk Fusion: it runs scripts against the design that is open,
looks at the result, and undoes what went wrong. Fusion stays the person's own window; Mahito
works in it alongside them.

## The loop

1. `status`: is Fusion reachable, which documents are open, is it busy.
2. `inspect`: what is in the design (bodies, sketches, parameters, joints, timeline, issues).
3. `run`: a script that makes one coherent change. It is one undo step. If it throws, nothing
   it did is kept.
4. Look at what came back: `result`, `changed`, and `issues` (features that now carry a warning
   or an error). Capture the viewport with `preview` when shape matters.
5. Wrong? `undo` takes the step back. Unsure before you start? `run` with `probe` executes the
   script, returns its result and discards the changes.
6. Before a long or risky stretch, `snapshot save`: a copy of the design as a local file, which
   `snapshot restore` opens as a new document. `undo` covers the last steps, a snapshot the rest.

## Things to know

- Scripts are JavaScript, not Python. `ma guide scripting` is the page to read before the first one.
- Fusion's API works in **centimetres and radians**, whatever units the document shows.
  `mm(40)` is 4, `deg(90)` is π/2, and `value("40 mm")` makes an expression in document units.
- `describe` answers questions about Fusion's API from the running Fusion itself: a type's members,
  a method's parameters and documentation, or a search by word. Use it instead of guessing names.
- A script that fails changes nothing. Read the error: it names the member that failed and, for a
  mistyped name, the one you probably meant.
- One command runs at a time. `BUSY` means another one is running; `USER_BUSY` means the person
  is in the middle of something in Fusion. Both are safe to retry.
- The default session is the document in front. Working alongside a person who switches
  documents? `session new <name>` or `session attach <name>` pins a session to one document.
- Manufacturing has three commands of its own (`cam enable`, `cam generate`, `cam post`):
  `ma guide cam`.
- Files a script writes (exports, pictures) stay inside the project folder.
- Some of Fusion is out of reach on purpose: cloud deletes, preferences, other add-ins, raw text
  commands, dialogs. `ma guide confinement` lists what and why.

## More

`ma guide scripting`, `ma guide recipes`, `ma guide cam`, `ma guide commands`, `ma guide errors`.

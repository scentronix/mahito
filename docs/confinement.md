# Confinement

What a Mahito script is kept from, how, and where the protection ends.

## What it is for

An agent writing scripts makes mistakes and can be misled by text it reads. Confinement keeps a
script from doing something expensive or irreversible on the way: deleting cloud data, saving
over a document, writing files anywhere on disk, sending a design somewhere, leaving handlers or
add-ins behind.

It is enforced by the engine, which runs inside Fusion for `ma fusion` and inside `ma` for documents.
It holds for whatever reaches the engine: the command line, the MCP server, another client on the
add-in's port.

It is **not** a sandbox around an agent that also has a shell on the machine. Such an agent can pass
`--allow` itself, or write files directly. To hold an agent to the confined surface, give it the MCP
server and no shell; `ma mcp` fixes the capabilities when it starts and no tool parameter can change
them. On Fusion's side, `~/.mahito/config.json` sets what no client can get past: `allow_ceiling`
lists the capabilities that can be given at all (`[]` for none), and `project_ceiling` names the folder
that every project folder has to be in. Without the second a client picks its own project folder, and
with it where files go. It takes both to keep files in one place: a script that is given `fs` writes
wherever it likes, so set `project_ceiling` and leave `fs` out of `allow_ceiling`.

## How it is enforced

1. **The language.** Scripts run in Psychoscript, which has no file, network or process access. The
   only way out is what the engine provides.
2. **The objects.** A script only holds objects of the API's classes, wrapped by the engine.
   Module-level functions, private members and what Python adds are not reachable.
3. **Rules on classes and members** (`crates/mahito-script/src/policy.rs`). A rule names a class and
   applies to everything that inherits from it. Some classes are closed whole (dialogs, `HttpRequest`,
   command definitions); of others single members are (`Document.save`,
   `Application.executeTextCommand`). The cloud data classes are closed by default: only lookups are
   open, so a method Autodesk adds later is closed until someone decides otherwise.
4. **File paths.** Text given for a parameter or property whose name says file, folder or path is
   taken from the project folder and has to stay inside it, with symbolic links followed. Beyond
   names: any text that reads as an absolute path, a home-relative path, a `file:` URL or a path with
   `..` in it is refused wherever it is passed, unless it is an absolute path inside the project folder.
   A document can come from somebody else, so the STEP files it names have to be in the project folder
   too, each time they are read, and are opened as in 5. A script that imports the part of a supplier, and
   `pull`, also name its file in the `.gitignore` beside it. That is only written in the project folder or in
   that of the document, wherever a link or the design says the file is. `fs` changes neither.
   `git` is not asked whether it has the file already: it can run programs that the project's settings name.
5. **Imports** (`crates/mahito-script/src/modules.rs`). A script can import `.js`, `.mjs` and `.json`
   files by a path that starts with `./` or `../`, and nothing else: no absolute paths, URLs or
   packages. The path goes through the same check as in 4, and the ending is checked again on the file
   a link leads to. On macOS and Linux the engine then opens each folder from the one before and
   follows no links on the way, so what changes after the check cannot lead out of the project folder.
   What is imported runs inside the same run, with the same capabilities and limits, once per run.
   All imported files together may have 256 KiB, the size a script may have. An error names the file
   and line and quotes no lines of it, but it can show a word or an expression: an unknown name, a
   regular expression that is broken. So an import can show a piece of a file that is not code.
   `fs` does not open other folders to imports: it is there for what Fusion's API reads and writes,
   and running code from anywhere is something else.
6. **What was worked out** is kept in `~/.mahito/worked-out`, in files that on macOS and Linux only
   their owner can read, and goes for the design when the text of a document and what is in the STEP
   files it names are the same. A project cannot bring such a file, because nothing in the project folder
   is looked at for it, and a script cannot write one without `fs`, because the folder is outside the
   project. Where the project folder is the home folder or one above it, `~/.mahito` is in it, with all
   that is there.
7. **Limits.** Time, steps, memory, output size, and the number of objects touched.
8. **Commands for what scripts are refused.** Posting from a script needs `fs`: an NC program writes
   where its own settings say, can send to Fusion Team and can open an editor. `cam post` does the
   same job with the output folder forced inside the project folder and the editor off, through a
   temporary NC program that is discarded afterwards.

The rules were checked against every class of Fusion 2707.1.38, for members with risky-looking names
that no rule covers. A new version of Fusion can bring new ones.

## Known gaps

- **A relative path under a name the rules do not recognise** is passed to Fusion as it is, and
  Fusion takes it from its own working directory. On macOS that is `/`, where the system lets nobody
  write, but `Users/<name>/file` leads from there to a folder that can be written to. Paths that are
  absolute or have `..` in them are caught whatever the name.
- **Text commands, add-ins and scripts are all or nothing.** With `text-commands` or `addins` a
  script can do anything Fusion can; those capabilities are for people who know that.
- **A post processor is a program in its own right.** `cam post` decides where the file goes; what
  the post itself does while it runs is not inspected. Posts come from Fusion's library or the
  person's own, never from a path a script supplies.
- **A `.json` file in the project can be read** by importing it, and a `.js` file runs. Keep secrets
  out of the project folder.
- **On Windows another program can race an import.** There the engine only looks at the path once
  more after opening, and a program that keeps swapping a folder for a link could get past that. It
  has to run on the machine already, and a script cannot make links.
- **Reading is open.** A script can read everything the API exposes about the open documents,
  including names of cloud projects and files, and return it. Confinement limits what a script
  changes and where data can go from inside Fusion, not what the agent learns.
- **The connection is not encrypted.** The add-in listens on its own machine unless told otherwise,
  and wants a token from a file only its owner can read. To reach Fusion on another machine, tunnel
  the port instead of exposing it.
- **The add-in is untested on Windows**, in a real Fusion there.

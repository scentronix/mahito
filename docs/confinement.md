# Confinement

What a Mahito script is kept from, how, and where the protection ends.

## What it is for

An agent writing scripts makes mistakes and can be misled by text it reads. Confinement keeps a
script from doing something expensive or irreversible on the way: deleting cloud data, saving
over a document, writing files anywhere on disk, sending a design somewhere, leaving handlers or
add-ins behind.

It is enforced inside Fusion, by the engine. It holds for whatever reaches the engine: the CLI,
the MCP server, another client speaking the protocol.

It is **not** a sandbox around an agent that also has a shell on the Fusion machine. Such an
agent can pass `--allow` itself, or write files directly. To hold an agent to the confined
surface, give it the MCP server and no shell there; `ma mcp` fixes the capabilities at start and
no tool parameter can change them. On the Fusion side, `allow_ceiling` in `~/.mahito/config.json`
caps what any client can be given (`{"allow_ceiling": []}` hands out nothing).

## How it is enforced

1. **The language.** Scripts run in Psychoscript, which has no file, network, process or module
   access. The only way out is the host table the engine provides.
2. **The mirror.** A script only holds objects of Fusion's API classes, wrapped by the engine.
   Module-level functions, private members and SWIG internals (`this`, `thisown`) are not
   mirrored.
3. **Rules on classes and members** (`crates/mahito-engine/src/policy.rs`). A rule names a class
   and applies to everything that inherits from it. Some classes are closed whole (dialogs,
   `HttpRequest`, command definitions); for others single members are (`Document.save`,
   `Application.executeTextCommand`). The cloud data classes are closed by default: only lookups
   are open, so a method Autodesk adds later is closed until someone decides otherwise.
4. **File paths.** A text value given for a parameter or property whose name says file, folder or
   path is resolved against the project folder and has to stay inside it, with symbolic links
   followed. Beyond names: any text that reads as an absolute path, a home-relative path, a
   `file:` URL or a path climbing out with `..` is refused wherever it is passed, unless it stays
   inside the project folder.
5. **Limits.** Time, steps, memory, output size, and the number of Fusion objects touched.
6. **Commands for what scripts are refused.** Post-processing from a script needs `fs`: an NC
   program writes where its own settings say, can send to Fusion Team and can open an editor.
   The `cam.post` command does the same job with the output folder forced inside the project
   folder and the editor off, through a temporary NC program that is discarded afterwards.

The rules are checked against the real API with `spike/probes/14_policy_audit.py`, which walks
every class of the running Fusion and lists members with risky-looking names that no rule covers.

## Known gaps

- **A relative path under a name the rules do not recognise** is passed to Fusion as it is, and
  Fusion resolves it against its own working directory (`/` on macOS, which is not writable).
  Absolute paths are caught regardless of the name.
- **Text commands, add-ins and scripts are all-or-nothing.** With `text-commands` or `addins` a
  script can do anything Fusion can; those capabilities are for people who know that.
- **A post processor is a program in its own right.** `cam.post` decides where the file goes;
  what the post itself does while it runs is not inspected. Posts come from Fusion's library
  or the person's own, never from a path a script supplies.
- **Reading is open.** A script can read everything the API exposes about the open documents,
  including names of cloud projects and files, and return it. Confinement limits what a script
  changes and where data can go from inside Fusion, not what the agent learns.
- **The connection has no encryption.** The add-in listens on localhost by default and
  authenticates with a token from a file only the user can read. To reach Fusion on another
  machine, tunnel the port (SSH, or a private network such as Tailscale) instead of exposing it.
- **Windows is untested.**

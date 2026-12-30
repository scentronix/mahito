# Confinement

A script can model, measure and export. It cannot reach the places where a mistake is expensive or
outlives the design. Each of those has a name, and only the person who starts Mahito can open it:
with `--allow fs` for one command, or `ma --allow fs mcp` for a whole server. A script cannot, and no
MCP tool has a parameter for it.

| Capability | What it opens | Why it is closed |
| --- | --- | --- |
| `fs` | File paths outside the project folder; posting NC code from a script. | An export could overwrite anything on the disk. |
| `cloud` | Saving, closing and opening documents; uploading, moving, sharing and deleting cloud data. | It reaches a team's data, and Fusion cannot undo it. |
| `libraries` | Changing the tool, post, machine, template and material libraries. | Other documents depend on them. Reading is free. |
| `text-commands` | `app.executeTextCommand`. | It goes around every other check. |
| `prefs` | Changing Fusion's preferences. | They outlive the script. |
| `addins` | Scripts, add-ins, command definitions, custom events. | They run any code at all. |
| `ui` | Dialogs, selection prompts, toolbars, print utilities. | They stop Fusion until somebody answers. |
| `net` | HTTP requests and web pages. | A design could leave the machine. |
| `events` | Subscribing to Fusion's events. | A handler would outlive the script. |

All but `fs` are about Fusion: a document of Mahito's has none of that to reach.

## Files

Every path a script gives (an export, a picture, an import) is taken from the project folder and has
to stay in it, links followed. Text that reads as an absolute path is checked wherever it is passed,
because the API takes paths in places that do not say so.

A script can import `.js`, `.mjs` and `.json` files of the project folder. They run under the same rules
and limits as the script. `fs` does not open other folders to imports.

## Limits

A run has a limit on time, steps, memory, output and the number of objects it holds. One that goes
past ends with `LIMIT` and leaves nothing behind.

## What this is not

It keeps a script from doing damage by accident, or because of instructions its author read
somewhere. It is no wall around an agent that also has a shell on this machine: that one can type
`--allow` itself. To hold an agent to what is described here, give it the MCP server and no shell.
Known gaps are in `docs/confinement.md` in the repository.

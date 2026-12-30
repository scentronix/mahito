# Confinement

A script can model, measure and export. It cannot reach the parts of Fusion where a mistake is
expensive or where it would leave the design behind. Each of those is a named capability. A script
never grants itself one: the person running Mahito does, with `--allow` on the command line, or
once for a whole MCP server with `ma mcp --allow ...`.

| Capability | What it unlocks | Why it is closed |
| --- | --- | --- |
| `fs` | File paths outside the project folder; post-processing from a script. | Exports and imports could read or overwrite anything on disk. The `cam post` command posts into the project folder without it. |
| `cloud` | Saving, closing and opening documents; versions and milestones; uploading, moving, copying, renaming, sharing and deleting cloud data. | These reach the team's shared data and cannot be undone from Fusion. |
| `libraries` | Changing the tool, post, machine, template and material libraries, and their defaults. | Other documents depend on them. Reading them is always allowed. |
| `text-commands` | `app.executeTextCommand`. | Raw text commands bypass every other check. |
| `prefs` | Changing Fusion's preferences. | They outlive the session and change Fusion for the person. |
| `addins` | Scripts, add-ins, command definitions, custom events. | They run arbitrary code inside Fusion. |
| `ui` | Message boxes, input boxes, dialogs, selection prompts, toolbars, palettes; sending an export to a print utility. | They block Fusion until a person answers, or start another program. |
| `net` | `HttpRequest` and opening URLs. | Design data could leave the machine. |
| `events` | Subscribing to Fusion's events. | Handlers would outlive the script. |

Without the capability, the call throws `DENIED` and the run is rolled back like any failed run.

A few calls are refused whatever is granted, because they cannot work from inside a script:
computing toolpaths is one, and the error names the command that does it (`cam generate`).

## The project folder

Every file path a script hands to Fusion (an export's filename, an image, an import) is resolved
against the project folder and has to stay inside it; a relative path is relative to it. Links
that lead out of the folder count as outside. On the command line the project folder is the
directory `ma` runs in, or `--project`.

## Limits

A run has a time limit, a step limit, a memory limit, and a cap on how many Fusion objects it may
touch. Running past one ends the script with `LIMIT` and rolls it back.

## What this is and is not

Confinement keeps an agent's script from doing damage by accident or by following bad
instructions it read somewhere. It is enforced inside Fusion, by the engine that runs the script.
It is not a wall around an agent that also has a shell on the same machine: such an agent can run
`ma` with `--allow`, or simply write files. To hold an agent to the confined surface, give it the
MCP server and no shell on the Fusion machine.

Known gaps are listed in `docs/confinement.md` in the repository.

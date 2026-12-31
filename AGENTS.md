# Working on Mahito

Read [docs/design.md](docs/design.md) before you change the modeller, the evaluation of a document, push and pull, or the add-in. It says why each is the way it is.

`nix develop -c scripts/test.sh` checks the format, the lints and every test that needs no Fusion. It has to pass before a commit.

`target` takes over 2 GB, and cargo never deletes what it built for an older version. Delete the `target` of a copy or worktree you made as soon as you are done with it: building it all again takes about a minute.

## What is right

- **Fusion decides.** A change to what a feature makes comes with a case in `parity/cases`, and `parity/golden` holds what Fusion measured for it. Only `cargo run --example parity record <case>` writes there, and it needs a running Fusion. A case that is not recorded fails the tests, so without Fusion leave it out and put its script in the PR.
- **Exact, or refused.** What the modeller cannot make exactly is `NEEDS_FUSION`. A new feature that fails leaves the document as it was. One that no longer works after an earlier change is left out of the model and listed in `issues`, so that it can be mended.
- **A test that fails has found something.** Mend the cause, and leave its assertion and tolerance as they are.
- **Faster means the same solids, bit for bit.** Give the design you measured in the commit, with its time before and after.

## What changes together

- A part of Fusion's API that Mahito now has: `crates/mahito-headless/src/api.txt`, with Fusion's own names and arguments, and the lists of what the modeller does in `README.md` and `crates/mahito-cli/src/guide/start.md`.
- Something Fusion turned out to do: the list under "What is right is what Fusion does" in `docs/design.md`.

## What agents read

The pages in `crates/mahito-cli/src/guide`, the texts in `crates/mahito-cli/src/commands.rs` and `mcp.rs`, the hints of errors and `skills/mahito/SKILL.md` cost every agent that uses Mahito a part of its context. Say a thing once, where it is needed, and rewrite a sentence before you add one.

## Commits

[Conventional Commits](https://www.conventionalcommits.org). release-please copies the subject of a `feat`, `fix` or `perf` into the changelog, so write it for someone who uses Mahito. It also writes `CHANGELOG.md` and the version numbers: leave those to it.

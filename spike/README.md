# spike: development tooling, never installed

Everything here exists to find out what Fusion really does and to shorten the edit loop while
working on Mahito. `ma install` does not install any of it and nothing in the product depends on it.

- `MahitoSpike/` is a Fusion add-in that runs Python sent to it over localhost, on Fusion's main
  thread, guarded by a token in `~/.mahito/spike.json`. That is exactly what the real add-in must
  never allow, so install it only on a machine you develop on, by copying or linking the folder
  into Fusion's `API/AddIns`, and remove it when you are done.
- `fx.py` sends code to it: `python3 spike/fx.py 'result = app.version'`, or a file on stdin.
- `dev_reload.py` (sent through `fx.py`) stops the running Mahito add-in and starts the one in
  this source tree, with the engine last built by `scripts/build.sh`, without restarting Fusion.
  Sessions do not survive it.
- `start_installed.py` starts the installed add-in instead, the way Fusion's own list does.
- `probes/` are the experiments behind the facts in `docs/design.md` and the rules in
  `crates/mahito-engine/src/policy.rs`, numbered in the order they were run: transactions and
  undo (02 to 06, 09), capture and export (07), loading the native engine (08), call overhead
  (10), the API's shape (11, 12), the path and policy audits over every class (13 to 15), and
  CAM (16 to 22). Probes use Fusion's API only: no `ctypes`, no Objective-C. One early probe that
  reached into AppKit crashed Fusion.

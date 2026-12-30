#!/usr/bin/env node
// Runs the `ma` that is for this system. The package has all of them, because npm 12 and later do
// not run an install script that could download the right one.
"use strict";
const { spawn } = require("node:child_process");
const path = require("node:path");

const programs = { "darwin arm64": "macos-arm64/ma", "linux x64": "linux-x64/ma", "linux arm64": "linux-arm64/ma", "win32 x64": "windows-x64/ma.exe", "win32 arm64": "windows-x64/ma.exe" };
const program = programs[`${process.platform} ${process.arch}`];
if (!program) {
  console.error(`error: there is no ma for ${process.platform} ${process.arch} here. Build it from source: https://github.com/scentronix/mahito#from-source`);
  process.exit(1);
}
const ma = spawn(path.join(__dirname, program), process.argv.slice(2), { stdio: "inherit" });
// Who stops this one means `ma`. Windows ends both with their console, and has no such signals.
const signals = process.platform === "win32" ? ["SIGINT"] : ["SIGINT", "SIGTERM", "SIGHUP", "SIGQUIT"];
for (const signal of signals) process.on(signal, () => ma.kill(signal));
ma.on("error", (error) => {
  console.error(`error: ma does not start: ${error.message}`);
  process.exit(1);
});
ma.on("exit", (code, signal) => {
  for (const each of signals) process.removeAllListeners(each);
  if (signal) process.kill(process.pid, signal);
  else process.exit(code);
});

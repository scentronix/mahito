//! Tells one build of `ma` from another. Designs that are kept worked out are only used by the build
//! that wrote them, and all builds between two releases have the same version.

use std::path::{Path, PathBuf};
use std::process::Command;

/// What the solids of a design can depend on.
const FROM: [&str; 9] = [
    "src",
    "../mahito-kernel/src",
    "../mahito-model/src",
    "Cargo.toml",
    "../mahito-kernel/Cargo.toml",
    "../mahito-model/Cargo.toml",
    "../../Cargo.toml",
    "../../Cargo.lock",
    "build.rs",
];

fn files(path: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(path) else { return out.push(path.to_owned()) };
    entries.flatten().for_each(|entry| files(&entry.path(), out));
}

fn main() {
    let mut all = Vec::new();
    for from in FROM {
        println!("cargo::rerun-if-changed={from}");
        files(Path::new(from), &mut all);
    }
    all.sort();
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut add = |bytes: &[u8]| {
        // With its length, so that nothing can move from one to the next.
        for b in bytes.len().to_le_bytes().iter().chain(bytes) {
            hash = (hash ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
        }
    };
    for file in all {
        add(file.to_string_lossy().as_bytes());
        add(&std::fs::read(&file).expect("the source reads"));
    }
    for name in ["TARGET", "PROFILE", "OPT_LEVEL", "CARGO_CFG_TARGET_FEATURE", "CARGO_ENCODED_RUSTFLAGS"] {
        add(std::env::var(name).unwrap_or_default().as_bytes());
    }
    let compiler = std::env::var_os("RUSTC").expect("cargo names the compiler");
    add(&Command::new(compiler).arg("-vV").output().expect("the compiler runs").stdout);
    println!("cargo::rustc-env=MAHITO_BUILD={hash:016x}");
}

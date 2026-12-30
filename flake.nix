{
  description = "Mahito: agent-first scripting for Autodesk Fusion";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    { nixpkgs, rust-overlay, ... }:
    let
      systems = [
        "aarch64-darwin"
        "aarch64-linux"
        "x86_64-linux"
      ];
      forAll =
        f:
        nixpkgs.lib.genAttrs systems (
          system:
          f (
            import nixpkgs {
              inherit system;
              overlays = [ rust-overlay.overlays.default ];
            }
          )
        );
    in
    {
      devShells = forAll (pkgs: {
        default = pkgs.mkShell {
          packages = [
            # The toolchain is pinned in rust-toolchain.toml, so rustup users get the same one.
            (pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml)
            # Runs the engine against the fake Fusion object model in tests. Fusion bundles its own Python.
            pkgs.python3
          ];
        };
      });
    };
}

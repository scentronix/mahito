{
  description = "Mahito: parametric CAD for agents, with Autodesk Fusion or without it";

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
            # Only for the tests of mahito-fusion: Fusion, which they stand in for, brings its own.
            pkgs.python3
          ];
        };
      });
    };
}

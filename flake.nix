{
  description = "Engrenage - A VintageStory server dashboard";

  inputs = {
    nixpkgs.url = "https://channels.nixos.org/nixpkgs-unstable/nixexprs.tar.zst";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
    }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = nixpkgs.lib.genAttrs systems;
    in
    {
      devShells = forAllSystems (
        system:
        let
          pkgs = import nixpkgs {
            inherit system;
            overlays = [ rust-overlay.overlays.default ];
          };
        in
        {
          default = pkgs.mkShell {
            packages = with pkgs; [
              # Rust toolchain derived from rust-toolchain.toml
              (rust-bin.fromRustupToolchainFile ./rust-toolchain.toml)
              bacon

              # Node toolchain
              nodejs_latest

              # DB toolchain
              sqlite
              sqlite-analyzer
              sqlitebrowser

              # Extra tools
              github-cli
              bruno
              git-cliff # Release-notes preview: `git cliff --latest --strip all`

              # Natively built chromium for the e2e suite on NixOS
              # (e2e/playwright.config.ts picks it up from PATH).
              chromium

              # Extra deps
              pkg-config
              clang
              dotnet-runtime_10
            ];

            # The VintageStory server launcher is a .NET apphost, which finds
            # its runtime through DOTNET_ROOT (it never consults PATH, and
            # the standard install locations do not exist on NixOS). Point
            # both the generic and arch-specific variable at the runtime
            # package's dotnet root; the dashboard's server child process
            # inherits them. X64 matches the VS server build we run.
            env = {
              DOTNET_ROOT = "${pkgs.dotnet-runtime_10}/share/dotnet";
              DOTNET_ROOT_X64 = "${pkgs.dotnet-runtime_10}/share/dotnet";
            };
          };
        }
      );
    };
}

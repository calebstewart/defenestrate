{
  description = "Defenestrate: a toy desktop you walk around in";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  # Builds the dependencies apart from our own code.
  inputs.crane.url = "github:ipetkov/crane";

  outputs =
    {
      self,
      nixpkgs,
      crane,
    }:
    let
      inherit (nixpkgs) lib;

      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = f: lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});

      mkPackages = pkgs: {
        defenestrate = pkgs.callPackage ./nix/package.nix { craneLib = crane.mkLib pkgs; };
      };

      formatter =
        pkgs:
        pkgs.nixfmt-tree.override {
          runtimeInputs = [ pkgs.rustfmt ];
          settings.formatter.rustfmt = {
            command = "rustfmt";
            options = [
              "--edition"
              "2024"
            ];
            includes = [ "*.rs" ];
          };
        };
    in
    {
      packages = forAllSystems (
        pkgs:
        let
          packages = mkPackages pkgs;
        in
        packages
        // {
          default = packages.defenestrate;
          # Not checks: they need a virtual machine, so KVM, and some minutes.
          session-test = pkgs.callPackage ./nix/session-test.nix {
            inherit (packages) defenestrate;
          };
          login-test = pkgs.callPackage ./nix/login-test.nix {
            inherit (packages) defenestrate;
            module = self.nixosModules.default;
          };
        }
      );

      overlays.default = final: _prev: mkPackages final;

      nixosModules.default = {
        # So that importing it twice is no mistake.
        key = "defenestrate";
        _file = ./nix/module.nix;
        imports = [ (import ./nix/module.nix mkPackages) ];
      };

      formatter = forAllSystems formatter;

      checks = forAllSystems (
        pkgs:
        let
          packages = mkPackages pkgs;
        in
        packages
        // packages.defenestrate.checks
        // {
          module = pkgs.callPackage ./nix/module-test.nix {
            inherit (packages) defenestrate;
            module = self.nixosModules.default;
          };
          # The tree root is explicit: the sandbox has no git checkout to find
          # it from.
          formatting =
            pkgs.runCommand "defenestrate-formatting" { nativeBuildInputs = [ (formatter pkgs) ]; }
              ''
                cp -r ${self} src
                chmod -R u+w src
                cd src
                treefmt --ci --walk filesystem --tree-root "$PWD"
                touch $out
              '';
        }
      );

      devShells = forAllSystems (
        pkgs:
        let
          packages = mkPackages pkgs;
        in
        {
          default = pkgs.mkShell {
            name = "defenestrate";
            inputsFrom = [ packages.defenestrate ];
            packages = with pkgs; [
              cargo
              rustc
              clippy
              rustfmt
              rust-analyzer
              dbus
              ffmpeg-headless
              foot
              xwayland-satellite
              (formatter pkgs)
            ];
            RUSTFLAGS = packages.defenestrate.rustflags;
          };
        }
      );
    };
}

{
  description = "text_killer: a terminal text editor with an IRC-style interface";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      # Intel Macs (x86_64-darwin) left nixpkgs in 26.11; they use the release zip.
      systems = [ "x86_64-linux" "aarch64-linux" "aarch64-darwin" ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      # nix build / nix profile install github:KaijuKiller/text_killer
      packages = forAllSystems (pkgs: rec {
        text_killer = pkgs.callPackage ./nix/package.nix { };
        default = text_killer;
      });

      # nix run github:KaijuKiller/text_killer -- notes.md
      apps = forAllSystems (pkgs: {
        default = {
          type = "app";
          program = "${self.packages.${pkgs.stdenv.hostPlatform.system}.default}/bin/text_killer";
          meta.description = "Terminal text editor with an IRC-style interface";
        };
      });

      # nixpkgs.overlays = [ text_killer.overlays.default ];  then pkgs.text_killer
      overlays.default = final: _prev: {
        text_killer = final.callPackage ./nix/package.nix { };
      };

      # imports = [ text_killer.nixosModules.default ];
      # programs.text_killer.enable = true;
      nixosModules.default = import ./nix/module.nix self;

      # nix develop: the tools to build and test it.
      devShells = forAllSystems (pkgs: {
        default = pkgs.mkShell {
          packages = with pkgs; [ cargo rustc clippy rustfmt ];
        };
      });

      formatter = forAllSystems (pkgs: pkgs.nixfmt-rfc-style);
    };
}

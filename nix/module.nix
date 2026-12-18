# NixOS module: programs.text_killer.enable = true;
self:
{ config, lib, pkgs, ... }:

let
  cfg = config.programs.text_killer;
in
{
  options.programs.text_killer = {
    enable = lib.mkEnableOption "text_killer, a terminal text editor with an IRC-style interface";

    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
      defaultText = lib.literalExpression "text_killer.packages.\${system}.default";
      description = "The text_killer package to install.";
    };

    clipboard = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = ''
        Also install wl-clipboard and xclip, which text_killer uses to copy and
        paste with other programs (Wayland and X11).
      '';
    };
  };

  config = lib.mkIf cfg.enable {
    environment.systemPackages = [ cfg.package ] ++ lib.optionals cfg.clipboard [ pkgs.wl-clipboard pkgs.xclip ];
  };
}

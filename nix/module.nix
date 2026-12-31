self:
{ config, lib, pkgs, ... }:

let
  cfg = config.programs.obsidra;
  package = cfg.package.override { withPortal = cfg.portal; };
in {
  options.programs.obsidra = {
    enable = lib.mkEnableOption "Obsidra, a file manager";
    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
      defaultText = lib.literalExpression "obsidra.packages.\${system}.default";
      description = "The package to use.";
    };
    portal = lib.mkEnableOption "Obsidra as a file window that other apps can use. It is chosen in the preferences of Obsidra";
  };

  config = lib.mkIf cfg.enable {
    # Also brings the policy to where polkit looks, for "Open as administrator".
    environment.systemPackages = [ package ];
    security.polkit.enable = lib.mkDefault true;
    services.dbus.packages = [ package ];
    xdg.portal.extraPortals = lib.mkIf cfg.portal [ package ];
  };
}

self:
{ config, options, lib, pkgs, ... }:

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

  options.programs.obsidra.admin = lib.mkOption {
    type = lib.types.bool;
    default = true;
    description = "Whether to switch on what \"Open as administrator\" needs: polkit and its program pkexec, which runs as root.";
  };

  config = lib.mkIf cfg.enable {
    # Also brings the policy to where polkit looks, for "Open as administrator".
    environment.systemPackages = [ package ];
    security.polkit = lib.mkIf cfg.admin ({
      enable = lib.mkDefault true;
    } // lib.optionalAttrs (options.security.polkit ? enablePkexecWrapper) {
      # Older versions of NixOS always have it.
      enablePkexecWrapper = lib.mkDefault true;
    });
    services.dbus.packages = [ package ];
    xdg.portal.extraPortals = lib.mkIf cfg.portal [ package ];
  };
}

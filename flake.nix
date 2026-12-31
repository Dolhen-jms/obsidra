{
  description = "Obsidra: a file manager for Linux in Rust, GTK 4 and libadwaita (fork)";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs, ... }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAll = f: nixpkgs.lib.genAttrs systems (s: f nixpkgs.legacyPackages.${s});
    in {
      packages = forAll (pkgs: { default = pkgs.callPackage ./nix/package.nix { }; });
      checks = forAll (pkgs: {
        package = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
        admin = import ./nix/test-admin.nix { inherit self pkgs; };
      });
      nixosModules.default = import ./nix/module.nix self;

      devShells = forAll (pkgs:
        let
          # Loaded with dlopen, so the linker does not know them: terminal, films, databases, Vulkan.
          loaded = with pkgs; [ vte-gtk4 mpv-unwrapped sqlite vulkan-loader libGL ];
          # The tests ask for 7z, and the 7-Zip of nixpkgs is called 7zz.
          sevenZip = pkgs.runCommand "7z" { } "mkdir -p $out/bin && ln -s ${pkgs._7zz}/bin/7zz $out/bin/7z";
        in {
          default = pkgs.mkShell {
            packages = with pkgs; [
              cargo rustc clippy rust-analyzer
              just cargo-deny python3 git
              pkg-config glib
              # What the tests and packaging/check.sh start.
              ffmpeg imagemagick libarchive _7zz sevenZip openssl acl bubblewrap poppler-utils libjpeg
              zip unzip lz4 squashfsTools dpkg rpm diffutils file util-linux
            ];
            buildInputs = with pkgs; [ gtk4 libadwaita librsvg adwaita-icon-theme oniguruma ];

            # It turns optimisation on, and a test looks for a function that gcc then leaves out.
            hardeningDisable = [ "fortify" ];

            RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";

            # One build folder for the repository and all its worktrees.
            shellHook = ''
              export CARGO_TARGET_DIR="''${CARGO_TARGET_DIR:-$HOME/.cache/cargo-target/obsidra}"
              export LD_LIBRARY_PATH="${pkgs.lib.makeLibraryPath loaded}''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
              export XDG_DATA_DIRS="${pkgs.gtk4}/share/gsettings-schemas/${pkgs.gtk4.name}:${pkgs.gsettings-desktop-schemas}/share/gsettings-schemas/${pkgs.gsettings-desktop-schemas.name}:${pkgs.shared-mime-info}/share:${pkgs.adwaita-icon-theme}/share:''${XDG_DATA_DIRS:-}"
            '';
          };
        });
    };
}

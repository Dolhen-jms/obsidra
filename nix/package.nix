# The same files as the other packages (packaging/install.sh), with what NixOS needs around them.
{
  lib,
  rustPlatform,
  pkg-config,
  wrapGAppsHook4,
  glib,
  gtk4,
  libadwaita,
  librsvg,
  oniguruma,
  adwaita-icon-theme,
  bubblewrap,
  vte-gtk4,
  mpv-unwrapped,
  sqlite,
  vulkan-loader,
  # Lets Obsidra be the file window of other apps. Off, as it is the desktop's to choose.
  withPortal ? false,
}:

rustPlatform.buildRustPackage {
  pname = "obsidra";
  version = builtins.replaceStrings [ "+" ] [ "." ] (lib.importTOML ../Cargo.toml).workspace.package.version;

  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [ ../Cargo.toml ../Cargo.lock ../LICENSE ../THIRD-PARTY-LICENSES.txt ../crates ../data ../packaging/install.sh ];
  };
  cargoLock.lockFile = ../Cargo.lock;

  cargoBuildFlags = [ "-p" "obsidra" "-p" "obsidra-admin" ];
  # The one place where the app looks for the helper that runs as root.
  env.OBSIDRA_LIBEXEC = "${placeholder "out"}/lib/obsidra";

  nativeBuildInputs = [ pkg-config glib wrapGAppsHook4 ];
  buildInputs = [ gtk4 libadwaita librsvg adwaita-icon-theme oniguruma ];

  # They want git, ffmpeg, namespaces and more: `just ci` runs them.
  doCheck = false;

  installPhase = ''
    runHook preInstall
    OBSIDRA_BIN=$(find target -path '*release/obsidra' -type f | head -n1) sh packaging/install.sh "$out"
  '' + lib.optionalString (!withPortal) ''
    rm -r "$out/share/xdg-desktop-portal"
    rm "$out/share/dbus-1/services/org.freedesktop.impl.portal.desktop.obsidra.service"
  '' + ''
    runHook postInstall
  '';

  # Without bubblewrap the programs that read foreign files would run without a sandbox.
  preFixup = ''
    gappsWrapperArgs+=(--suffix PATH : ${lib.makeBinPath [ bubblewrap ]})
  '';

  # Loaded with dlopen, so the linker does not know them. Not through LD_LIBRARY_PATH, which would reach every program
  # that is started from the app.
  postFixup = ''
    patchelf --add-rpath ${lib.makeLibraryPath [ vte-gtk4 mpv-unwrapped sqlite vulkan-loader ]} "$out/bin/.obsidra-wrapped"
  '';

  meta = {
    description = "Fast, good-looking file manager in Rust with GTK 4 (fork)";
    homepage = "https://github.com/Dolhen-jms/obsidra";
    license = lib.licenses.mit;
    platforms = lib.platforms.linux;
    mainProgram = "obsidra";
  };
}

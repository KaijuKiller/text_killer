# Builds text_killer from this source tree with the nixpkgs Rust toolchain.
{ lib, rustPlatform, installShellFiles }:

let
  cargo = lib.importTOML ../Cargo.toml;
in
rustPlatform.buildRustPackage {
  pname = "text_killer";
  inherit (cargo.package) version;

  # Only what the build needs, so unrelated edits don't trigger a rebuild.
  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../src
      ../LICENSE
      ../THIRD-PARTY-LICENSES.txt
      ../MANUAL.txt
      ../packaging/text_killer.1
      ../packaging/text_killer.desktop
      ../packaging/icons/text_killer.svg
    ];
  };

  cargoLock.lockFile = ../Cargo.lock;

  nativeBuildInputs = [ installShellFiles ];

  postInstall = ''
    substitute packaging/text_killer.1 text_killer.1 --replace-fail @VERSION@ ${cargo.package.version}
    installManPage text_killer.1
    install -Dm644 packaging/text_killer.desktop $out/share/applications/text_killer.desktop
    install -Dm644 packaging/icons/text_killer.svg $out/share/icons/hicolor/scalable/apps/text_killer.svg
    install -Dm644 MANUAL.txt $out/share/doc/text_killer/MANUAL.txt
    install -Dm644 THIRD-PARTY-LICENSES.txt $out/share/doc/text_killer/THIRD-PARTY-LICENSES.txt
  '';

  meta = {
    description = "Terminal text editor with an IRC-style interface, page view, notes and office document support";
    longDescription = ''
      text_killer is a terminal text editor with an IRC-client look. It shows
      documents as side-by-side pages, keeps a notebook of nested Markdown
      notes, highlights 93 languages, opens office documents and e-books
      (.odt, .docx, .xlsx, .pptx, .rtf, .epub and more) as editable text, and
      saves .odt, .docx and .rtf.
    '';
    homepage = "https://github.com/KaijuKiller/text_killer";
    license = lib.licenses.mit;
    mainProgram = "text_killer";
    platforms = lib.platforms.unix;
  };
}

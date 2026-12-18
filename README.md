# text_killer

<img src="packaging/icons/text_killer-256.png" alt="" width="96" align="right">

A terminal text editor with an IRC-client look, built on `ratatui`. Its
only other direct dependency is `unicode-width`, which `ratatui` already
uses. Document conversion (ZIP, DEFLATE, XML, RTF) is implemented in the
project itself.

![Two Letter pages side by side](docs/screenshots/pages-wide.png)

## Install

Download an installer or portable build for Windows, macOS or Linux (.deb,
.rpm, Arch .pkg.tar.zst) from the [Releases](../../releases) page. Section 2
of [`MANUAL.txt`](MANUAL.txt) explains which file to pick and how to install
it. On Arch Linux:

```
sudo pacman -U text_killer-bin-<version>-1-x86_64.pkg.tar.zst
```

On NixOS, or anywhere with Nix (a flake with a package, an overlay and a
NixOS module):

```
nix run github:KaijuKiller/text_killer
nix profile install github:KaijuKiller/text_killer
```

```nix
# flake.nix
inputs.text_killer.url = "github:KaijuKiller/text_killer";
# in the system's modules
imports = [ inputs.text_killer.nixosModules.default ];
programs.text_killer.enable = true;
```

The packages are built by `packaging/build_packages.py`
(see [`packaging/README.txt`](packaging/README.txt)).

From source:

```
cargo build --release
./target/release/text_killer [FILE]...
./target/release/text_killer --cat report.docx
./target/release/text_killer --convert notes.md notes.odt
```

## Features

* **Notes** (Alt+N): a notebook of nested notes in its own section of the sidebar, below the open documents (Story › Characters › Character 1); either section folds away to its heading. Every note is a plain Markdown file and every branch a folder, so other Markdown note apps can open the same notebook. `[[Links]]` between notes (Alt+O follows one, creating the note if needed), renaming updates the links, search across all notes, `- [ ]` checkboxes (Alt+X), and deleted notes go to a `.trash` folder.
* **Page view** (optional; the continuous view is the default): documents laid out as US Letter pages (65×54 characters) side by side, as many as fit (Auto, up to 12) or a fixed number. Pages can be shown at actual size or stretched to fill the window (Page scaling). A4, Legal, A5, Wide and custom sizes. The continuous view can optionally soft-wrap long lines. **Alt+P** switches between the continuous view and pages that fill the window.
* **Page breaks** (Alt+Enter) that become real page breaks in .odt, .docx and .rtf.
* **Saved settings**: optionally remember the theme and/or the page view, layout and notebook across sessions (Options › Settings).
* **Right-click menu** with cut, copy, paste, select all, find, undo and redo (plus link, checkbox, tab and note actions where they apply).
* Copy and paste with other programs through the system clipboard (on Linux with `wl-clipboard` or `xclip`).
* Left sidebar lists open documents like an IRC client's channel list (F6 to focus, Alt-1..9 to jump).
* Options menu (F2 / Ctrl-P) for File, Edit, Format, Lines, View (Theme, Page view, Page size), Document, Notes and Settings.
* 11 colour themes: **Entropy** (the Entropy_OS red & black, the default), Midnight, Matrix, Amber, Ocean, Frost, Solar, Irssi, WeeChat, Classic and Paper. Truecolor, with an automatic 256-colour fallback.
* File browser for opening and saving (Ctrl-O, F12).
* IRC-style command line (Ctrl-L), e.g. `/open`, `/saveas`, `/find`, `/replace`, `/goto`, `/pages`, `/theme`.
* Syntax highlighting for 93 languages and file types.
* Documents open as editable Markdown-style text. Open and save: `.odt`, `.docx`, `.rtf`, `.gz`. Open only: `.ods`, `.odp`, `.fod*`, `.xlsx`, `.pptx`, `.epub`.
* UTF-8/UTF-16/Latin-1 and LF/CRLF/CR preserved; binary files open as a read-only hex dump.

## Screenshots

| | |
|---|---|
| ![Four pages on an ultrawide, with a page break](docs/screenshots/pages-ultra.png) | ![Actual size vs. fill window](docs/screenshots/page-scaling.png) |
| Four pages on an ultrawide, with a page break | Page scaling: actual size vs. fill window |
| ![Six of the eleven themes](docs/screenshots/themes.png) | ![The continuous view](docs/screenshots/editor.png) |
| Six of the eleven themes | The continuous view (the default) |

Press **F1** in the editor for key bindings. The full manual is in `MANUAL.txt`.

## Credits

Created by **kaiju_killer**, who came up with the idea, chose the features and
publishes the releases.

The code, documentation, packaging and installers were written by **Claude**
(Claude Opus 5.5, an AI model by [Anthropic](https://www.anthropic.com)) using
[Claude Code](https://claude.com/claude-code), working from kaiju_killer's
requests and feedback. The commit history shows Claude as the author for
this reason.

## License

License: MIT (see [`LICENSE`](LICENSE)). Notices for the open-source components compiled into the program are in [`THIRD-PARTY-LICENSES.txt`](THIRD-PARTY-LICENSES.txt) (also shown by `text_killer --licenses`); regenerate it with `python3 packaging/third_party_licenses.py` after changing dependencies.

#!/bin/sh
# text_killer installer for any Linux distribution.
#   ./install.sh            install system-wide to /usr/local (asks for sudo)
#   ./install.sh --user     install for the current user to ~/.local
#   ./install.sh --uninstall [--user]
set -eu
here=$(cd "$(dirname "$0")" && pwd)
mode=system
action=install
for a in "$@"; do
  case "$a" in
    --user) mode=user ;;
    --uninstall) action=uninstall ;;
    -h|--help) sed -n '2,5p' "$0"; exit 0 ;;
    *) echo "unknown option: $a" >&2; exit 2 ;;
  esac
done
if [ "$mode" = user ]; then
  prefix="$HOME/.local"; sudo=""
else
  prefix="/usr/local"
  if [ "$(id -u)" -eq 0 ]; then sudo=""; else sudo="sudo"; fi
fi
bin="$prefix/bin/text_killer"
man="$prefix/share/man/man1/text_killer.1"
desktop="$prefix/share/applications/text_killer.desktop"
icon="$prefix/share/icons/hicolor/scalable/apps/text_killer.svg"
doc="$prefix/share/doc/text_killer"
if [ "$action" = uninstall ]; then
  $sudo rm -f "$bin" "$man" "$desktop" "$icon"
  $sudo rm -rf "$doc"
  echo "text_killer removed from $prefix"
  exit 0
fi
$sudo mkdir -p "$prefix/bin" "$prefix/share/man/man1" "$prefix/share/applications" "$doc" "$(dirname "$icon")"
$sudo install -m 755 "$here/text_killer" "$bin"
$sudo install -m 644 "$here/text_killer.1" "$man"
$sudo install -m 644 "$here/text_killer.desktop" "$desktop"
$sudo install -m 644 "$here/text_killer.svg" "$icon"
# Let menus pick up the new icon now (harmless if the tool is missing).
$sudo gtk-update-icon-cache -q -t "$prefix/share/icons/hicolor" 2>/dev/null || true
$sudo install -m 644 "$here/MANUAL.txt" "$here/LICENSE" "$here/THIRD-PARTY-LICENSES.txt" "$doc/"
echo "text_killer installed to $bin"
# A copy from a .deb/.rpm/Arch package lives in /usr/bin. This one comes
# first on PATH, so it would hide (and outlive) updates of the package.
if [ -f /usr/bin/text_killer ] && [ "$prefix" != /usr ]; then
  echo "Note: text_killer is also installed by your package manager (/usr/bin/text_killer)."
  echo "  This copy in $prefix/bin runs instead of it, so package updates would not"
  echo "  take effect. Keep only one: remove this copy with"
  echo "    $0 --uninstall$( [ "$mode" = user ] && echo ' --user')"
  echo "  or remove the package with your package manager."
fi
case ":$PATH:" in
  *":$prefix/bin:"*) ;;
  *) echo "Note: $prefix/bin is not on your PATH. Add it, e.g.:"
     echo "  echo 'export PATH=\"$prefix/bin:\$PATH\"' >> ~/.profile" ;;
esac
echo "Run: text_killer myfile.txt   (uninstall: $0 --uninstall$( [ "$mode" = user ] && echo ' --user'))"

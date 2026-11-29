# Warns about copies of text_killer installed by hand (the tarball's
# install.sh). They come first on PATH, so they run instead of the
# packaged /usr/bin/text_killer. Shared by the .deb, .rpm and Arch packages.
tk_stale_copy_check() {
  tk_found=0
  for tk_f in /usr/local/bin/text_killer /root/.local/bin/text_killer /home/*/.local/bin/text_killer; do
    [ -f "$tk_f" ] || continue
    if [ "$tk_found" = 0 ]; then
      echo "text_killer: WARNING: found a copy installed by hand (with install.sh)."
      echo "  It runs instead of this package's /usr/bin/text_killer, so you would"
      echo "  keep getting that older version. Remove it with:"
      tk_found=1
    fi
    echo "    sudo rm \"$tk_f\""
  done
  if [ "$tk_found" = 1 ]; then
    echo "  then open a new terminal (or run: hash -r)."
  fi
  return 0
}

#!/usr/bin/env bash
# Copyright (c) 2016 Tony Kuzub, contributor and maintainer (1@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
# Uninstall @NAME@ (@CRATE@) from Linux or macOS: the VST3, the CLAP, the AAX (macOS) and the standalone
# application, from every place the release notes say to put them. Asks first; -y does not ask.
#   bash uninstall.sh        (macOS: double-click "uninstall.command")
set -u
CRATE='@CRATE@'; NAME='@NAME@'
if [ "$(uname)" = Darwin ]; then
  P=("$HOME/Library/Audio/Plug-Ins/VST3/$CRATE.vst3" "/Library/Audio/Plug-Ins/VST3/$CRATE.vst3"
     "$HOME/Library/Audio/Plug-Ins/CLAP/$CRATE.clap" "/Library/Audio/Plug-Ins/CLAP/$CRATE.clap"
     "/Library/Application Support/Avid/Audio/Plug-Ins/$NAME.aaxplugin"
     "/Applications/$NAME.app" "$HOME/Applications/$NAME.app")
else
  P=("$HOME/.vst3/$CRATE.vst3" "/usr/lib/vst3/$CRATE.vst3" "/usr/local/lib/vst3/$CRATE.vst3"
     "$HOME/.clap/$CRATE.clap" "/usr/lib/clap/$CRATE.clap" "/usr/local/lib/clap/$CRATE.clap"
     "$HOME/.local/bin/$NAME" "/usr/local/bin/$NAME" "$HOME/.local/bin/$CRATE-standalone")
fi
found=(); for p in "${P[@]}"; do [ -e "$p" ] && found+=("$p"); done
if [ ${#found[@]} -eq 0 ]; then echo "$NAME is not installed in the usual places."; exit 0; fi
echo "Uninstall $NAME — these will be removed:"; printf '  %s\n' "${found[@]}"
if [ "${1:-}" != -y ]; then read -r -p "Remove them? [y/N] " a; [[ "$a" =~ ^[Yy] ]] || { echo "Nothing removed."; exit 0; }; fi
for p in "${found[@]}"; do
  if [ -w "$(dirname "$p")" ]; then rm -rf "$p"; else sudo rm -rf "$p"; fi && echo "removed  $p"
done
echo "$NAME uninstalled. Rescan plug-ins in your host."

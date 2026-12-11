#!/usr/bin/env bash
set -eu
data="${XDG_DATA_HOME:-$HOME/.local/share}"
rm -f -- "$HOME/.local/bin/convert-3mf-universal" "$data/kio/servicemenus/3mf-universal.desktop" "$data/kservices5/ServiceMenus/3mf-universal.desktop"
echo "Dolphin integration removed; reference preferences preserved."

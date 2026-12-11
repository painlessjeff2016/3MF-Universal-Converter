#!/usr/bin/env bash
set -euo pipefail
dir="$(cd -- "$(dirname -- "$0")" && pwd)"
bin="$HOME/.local/bin"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
config="${XDG_CONFIG_HOME:-$HOME/.config}/3mf-universal-converter/dolphin"
trash=0
reference=""
while (( $# )); do
    case "$1" in
        --trash-original) trash=1; shift ;;
        --reference) reference="$(realpath -- "$2")"; shift 2 ;;
        *) echo "Unknown option: $1" >&2; exit 1 ;;
    esac
done
[[ -z "$reference" || -f "$reference" ]] || exit 1
mkdir -p -- "$bin" "$config" "$data/kio/servicemenus" "$data/kservices5/ServiceMenus"
install -m755 "$dir/convert-3mf-universal" "$bin/convert-3mf-universal"
# Use an absolute launcher path, escaped for the Desktop Entry Exec grammar.
launcher="$bin/convert-3mf-universal"
launcher=${launcher//\\/\\\\\\\\}
launcher=${launcher//\"/\\\\\"}
launcher=${launcher//\$/\\\\\$}
launcher=${launcher//\`/\\\\\`}
launcher=${launcher//%/%%}
for menu in "$data/kio/servicemenus" "$data/kservices5/ServiceMenus"; do
    while IFS= read -r line; do
        if [[ "$line" == Exec=convert-3mf-universal* ]]; then
            printf 'Exec="%s"%s\n' "$launcher" "${line#Exec=convert-3mf-universal}"
        else printf '%s\n' "$line"; fi
    done < "$dir/3mf-universal.desktop" > "$menu/3mf-universal.desktop"
    chmod 755 "$menu/3mf-universal.desktop"
done
[[ -z "$reference" ]] || printf '%s\n' "$reference" > "$config/reference"
if (( trash )); then touch "$config/trash-original"; else rm -f -- "$config/trash-original"; fi
echo "Installed Dolphin actions. Restart Dolphin if necessary."

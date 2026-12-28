#!/usr/bin/env bash
# Makes plainleaf.icns from icon.svg. Run it after changing the icon.
# Needs rsvg-convert and Pillow. macOS icons have an empty margin.
set -euo pipefail
cd "$(dirname "$0")"
png=$(mktemp)
trap 'rm -f "$png"' EXIT
rsvg-convert -w 824 -h 824 ../icon.svg -o "$png"
python3 - "$png" <<'PY'
import sys
from PIL import Image
icon = Image.new("RGBA", (1024, 1024))
icon.paste(Image.open(sys.argv[1]), (100, 100))
icon.save("plainleaf.icns")
PY

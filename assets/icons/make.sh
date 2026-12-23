#!/bin/bash
# Draws the PNG files and lenny.ico from the SVG files. Needs rsvg-convert and ImageMagick 7.
# lenny.svg has the geometry of the phone icon (android/.../drawable/ic_launcher_foreground.xml).
set -euo pipefail
cd "$(dirname "$0")"
draw() {
    svg=lenny.svg
    [ "$1" -gt 48 ] || svg=lenny-small.svg
    rsvg-convert -w "$1" -h "$1" "$svg" -o "$2"
}
for s in 16 24 32 48 64 128 256 512; do draw "$s" "hicolor/${s}x$s.png"; done
magick hicolor/{16x16,24x24,32x32,48x48,64x64,128x128,256x256}.png lenny.ico

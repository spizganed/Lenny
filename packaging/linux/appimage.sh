#!/usr/bin/env bash
# Builds Lenny-<version>-x86_64.AppImage.
# Usage: appimage.sh <version> <ffmpeg-dir> <out-dir>
# ffmpeg-dir: the output of packaging/ffmpeg/build.sh linux.
# Run on debian:12, so that the file also starts on older systems (release.yml).
set -euo pipefail

usage="usage: $0 <version> <ffmpeg-dir> <out-dir>"
ver=${1:?$usage}
ff=$(cd "${2:?$usage}" && pwd)
mkdir -p "${3:?$usage}"
out=$(cd "$3" && pwd)
cd "$(dirname "$0")/../.."

PKG_CONFIG_PATH=$ff/lib/pkgconfig cargo build --release --locked -p lenny-desktop -p lenny-obs

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# fetch <file> <url> <sha256>
fetch() {
    curl -fsSL -o "$work/$1" "$2"
    echo "$3  $work/$1" | sha256sum -c -
}
fetch linuxdeploy \
    https://github.com/linuxdeploy/linuxdeploy/releases/download/1-alpha-20251107-1/linuxdeploy-x86_64.AppImage \
    c20cd71e3a4e3b80c3483cef793cda3f4e990aca14014d23c544ca3ce1270b4d
fetch runtime https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 \
    2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
chmod +x "$work/linuxdeploy"

app=$work/AppDir
id=io.github.spizganed.Lenny
for s in 16 24 32 48 64 128 256 512; do
    install -Dm644 "assets/icons/hicolor/${s}x$s.png" "$app/usr/share/icons/hicolor/${s}x$s/apps/$id.png"
done
# OBS cannot load a file from inside an AppImage: it has to be copied out.
install -Dm644 target/release/liblenny_obs.so "$app/usr/share/lenny/obs/lenny-obs.so"
doc=$app/usr/share/doc/lenny
mkdir -p "$doc/ffmpeg"
cp LICENSE "$doc/"
cp "$ff"/licenses/* "$ff/BUILDINFO" "$doc/ffmpeg/"
cp crates/lenny-support/licences/FFmpeg.txt "$doc/ffmpeg/SOURCE.txt"

# Excluded: these load drivers or plugins from paths of the system. A copy
# would not find them on another distribution.
APPIMAGE_EXTRACT_AND_RUN=1 LD_LIBRARY_PATH=$ff/lib \
    LDAI_RUNTIME_FILE=$work/runtime LDAI_OUTPUT=$out/Lenny-$ver-x86_64.AppImage \
    "$work/linuxdeploy" --appdir "$app" --executable target/release/lenny \
    --desktop-file "packaging/linux/$id.desktop" \
    --exclude-library 'libpipewire-0.3.so*' --exclude-library 'libva.so*' \
    --exclude-library 'libva-drm.so*' --exclude-library 'libva-x11.so*' \
    --exclude-library 'libvulkan.so*' --exclude-library 'libdrm.so*' \
    --exclude-library 'libEGL.so*' --exclude-library 'libGL.so*' \
    --output appimage

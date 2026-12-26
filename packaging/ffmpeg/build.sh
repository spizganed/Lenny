#!/usr/bin/env bash
# Builds the small FFmpeg of Lenny: the H.264 and HEVC decoders, their GPU
# forms and swscale. No encoders, demuxers, protocols or filters.
# Usage: build.sh linux|windows <out-dir>
# Needs curl, make, nasm, pkg-config and xz. linux: a C compiler, libva-dev,
# libdrm-dev. windows: gcc-mingw-w64-x86-64 (a cross build, for MSVC too).
set -euo pipefail

os=${1:-} out=${2:-}
case $os in linux | windows) ;; *) echo "usage: $0 linux|windows <out-dir>" >&2; exit 2 ;; esac
[ -n "$out" ] || { echo "usage: $0 linux|windows <out-dir>" >&2; exit 2; }
mkdir -p "$out"
out=$(cd "$out" && pwd)
self=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/dl" "$work/ffmpeg" "$work/nvcodec" "$work/deps"

# fetch <file> <url> <sha256>
fetch() {
    curl -fsSL -o "$work/dl/$1" "$2"
    echo "$3  $work/dl/$1" | sha256sum -c -
}
fetch ffmpeg-9.1.tar.xz https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz \
    1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433
fetch nv-codec-headers-n12.1.14.0.tar.gz \
    https://github.com/FFmpeg/nv-codec-headers/archive/refs/tags/n12.1.14.0.tar.gz \
    2fefaa227d2a3b4170797796425a59d1dd2ed5fd231db9b4244468ba327acd0b
tar -xf "$work/dl/ffmpeg-9.1.tar.xz" -C "$work/ffmpeg" --strip-components=1
tar -xf "$work/dl/nv-codec-headers-n12.1.14.0.tar.gz" -C "$work/nvcodec" --strip-components=1
make -C "$work/nvcodec" PREFIX="$work/deps" install

hwaccels=h264_nvdec,hevc_nvdec
if [ "$os" = linux ]; then
    hwaccels+=,h264_vaapi,hevc_vaapi
    # -lenny: libavcodec-lenny.so never clashes with a distro FFmpeg.
    flags=(--enable-vaapi --enable-libdrm --extra-cflags=-fPIC --build-suffix=-lenny)
else
    # The d3d11va2 ones live in objects that only the d3d11va ones build.
    hwaccels+=,h264_d3d11va,h264_d3d11va2,hevc_d3d11va,hevc_d3d11va2
    # -static: libgcc goes into the DLLs.
    flags=(--target-os=mingw32 --arch=x86_64 --cross-prefix=x86_64-w64-mingw32-
        --pkg-config=pkg-config --enable-d3d11va --extra-ldflags=-static)
fi
# shellcheck disable=SC2054 # commas belong to the options
configure=(
    --prefix="$out" --pkg-config-flags=--static
    --enable-gpl --enable-shared --disable-static
    --disable-everything --disable-autodetect --disable-doc --disable-debug
    --disable-programs --disable-network
    --disable-avdevice --disable-avfilter --disable-swresample
    --enable-decoder=h264,hevc
    --enable-hwaccel="$hwaccels"
    --enable-ffnvcodec --enable-cuda --enable-nvdec
    "${flags[@]}"
)
cd "$work/ffmpeg"
PKG_CONFIG_PATH=$work/deps/lib/pkgconfig ./configure "${configure[@]}" ||
    { tail -40 ffbuild/config.log >&2; exit 1; }
make -j"$(nproc)"
make install

mkdir -p "$out/licenses" "$out/source"
cp COPYING.GPLv2 COPYING.LGPLv2.1 LICENSE.md "$out/licenses/"
# nv-codec-headers has no licence file; the MIT text is a header comment.
sed -n '1,/\*\//p' "$work/nvcodec/include/ffnvcodec/dynlink_cuda.h" > "$out/licenses/nvcodec-MIT.txt"
printf 'ffmpeg 9.1, nv-codec-headers n12.1.14.0\nconfigure: %s\n' "${configure[*]}" > "$out/BUILDINFO"
# The complete source, for the release.
cp "$work"/dl/* "$self" "$out/BUILDINFO" "$out/source/"

if [ "$os" = windows ]; then
    x86_64-w64-mingw32-strip --strip-unneeded "$out"/bin/*.dll
    rm -rf "$out/share" "$out"/lib/*.dll.a "$out"/lib/*.def
    mv "$out"/bin/*.lib "$out/lib/" # ffmpeg-sys-next reads FFMPEG_DIR/lib
else
    for f in "$out"/lib/*.so.*.*.*; do
        strip --strip-unneeded "$f"
        if command -v patchelf >/dev/null 2>&1; then
            patchelf --set-rpath '$ORIGIN' "$f"
        fi
    done
    # The build works from any folder.
    sed -i "s#$out#\${pcfiledir}/../..#g" "$out"/lib/pkgconfig/*.pc
    # ffmpeg-sys-next asks pkg-config for libavcodec, not libavcodec-lenny.
    for f in "$out"/lib/pkgconfig/*-lenny.pc; do
        ln -sf "$(basename "$f")" "${f%-lenny.pc}.pc"
    done
fi

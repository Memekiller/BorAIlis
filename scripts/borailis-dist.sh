#!/usr/bin/env bash
# BORAILIS: the built viewer, its icon, its licences and a note, as one
# archive: borailis-dist.sh <linux|windows|macos> <built exe> <folder>
# (borailis-package.sh and .github/workflows/borailis-build.yml). Prints the
# archive's path.
set -euo pipefail
system=$1 exe=$2 dist=$3
root=$(cd "$(dirname "$0")/.." && pwd)
version=$("$exe" --version --language=en | awk '{print $NF}' | tr -d '\r')
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+ ]] || { echo "Unexpected version: $version" >&2; exit 1; }
mkdir -p "$dist"
dist=$(cd "$dist" && pwd)
name="BorAIlis-$version-$system"
out="$dist/$name"
rm -rf "$out"
mkdir -p "$out"

files=$out
case $system in
windows)
    cp "$exe" "$out/borailis.exe"
    start='Start borailis.exe. It is not signed: Windows may ask first (More info, Run anyway).'
    ;;
linux)
    # in bin/: the layout Ibasho needs to start it (control/mod.rs `startable`)
    mkdir "$out/bin"
    strip --strip-debug -o "$out/bin/borailis" "$exe"
    cp "$root/assets/borailis/borailis-logo-256.png" "$out/borailis.png"
    start='Start it with bin/borailis. It needs glibc 2.39 or later (Ubuntu 24.04, Fedora 40, Arch).'
    ;;
macos)
    app="$out/BorAIlis.app/Contents"
    files="$app/Resources"
    mkdir -p "$app/MacOS" "$files"
    cp "$exe" "$app/MacOS/borailis"
    printf 'APPL????' > "$app/PkgInfo"
    plain=${version%%[-+]*}
    sed -e "s/@VERSION@/$plain/" -e 's/Aurora Viewer/BorAIlis/g' -e 's/org.aurora-viewer.AuroraViewer/org.borailis.BorAIlis/' \
        -e 's#<string>aurora-viewer</string>#<string>borailis</string>#' -e 's#<string>Aurora</string>#<string>BorAIlis</string>#' \
        "$root/packaging/macos/Info.plist" > "$app/Info.plist"
    for l in "$root"/packaging/macos/*.lproj; do
        mkdir -p "$files/$(basename "$l")"
        for f in "$l"/*; do
            sed 's/Aurora Viewer/BorAIlis/g' "$f" > "$files/$(basename "$l")/$(basename "$f")"
        done
    done
    set=$(mktemp -d)/BorAIlis.iconset
    mkdir -p "$set"
    for s in 16 32 128 256 512; do
        sips -z $s $s "$root/assets/borailis/borailis-logo.png" --out "$set/icon_${s}x$s.png" > /dev/null
        sips -z $((s * 2)) $((s * 2)) "$root/assets/borailis/borailis-logo.png" --out "$set/icon_${s}x$s@2x.png" > /dev/null
    done
    iconutil -c icns "$set" -o "$files/BorAIlis.icns"
    start='Open BorAIlis.app (Apple Silicon). It is not notarized: allow it once in System Settings, Privacy & Security, Open Anyway.'
    ;;
*) echo "Unknown system: $system" >&2; exit 1 ;;
esac

cp "$root/LICENSE" "$root/NOTICE.md" "$root/THIRD-PARTY-LICENSES.md" "$files/"
# the licences of the fonts, dictionaries and code inside the program
git -C "$root" ls-files '*/*LICENSE*' 'crates/aurora-viewer/assets/dictionaries/README.md' | while read -r f; do
    mkdir -p "$files/licences/$(dirname "$f")"
    cp "$root/$f" "$files/licences/$f"
done
cat > "$out/README.txt" <<TXT
BorAIlis $version

A modified version of Aurora Viewer (github.com/Aurora-Viewer/Aurora-Viewer).
It is not made, endorsed or supported by the Aurora Viewer team, nor by
Linden Lab. Free software under the GNU GPL, version 3 or later (LICENSE);
its source is in BorAIlis-$version-source.tar.gz, given with this archive.

$start
The agent needs Ibasho (github.com/studio-quire/ibasho), a Claude account and
an avatar flagged as a scripted agent, all your own. Your own Claude can set
it up: github.com/Memekiller/BorAIlis, docs/borailis-setup.md.
TXT

cd "$dist"
case $system in
windows) archive="$name.zip" && rm -f "$archive" && 7z a -tzip "$archive" "$name" > /dev/null ;;
macos) codesign --force --sign - "$out/BorAIlis.app" && codesign --verify --strict "$out/BorAIlis.app"
    archive="$name.zip" && ditto -c -k --keepParent "$name" "$archive" ;;
*) archive="$name.tar.gz" && tar -czf "$archive" "$name" ;;
esac
rm -rf "$out"
echo "$dist/$archive"

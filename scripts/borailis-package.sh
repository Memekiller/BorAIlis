#!/usr/bin/env bash
# BORAILIS: a Linux build of BorAIlis to give to someone (docs/borailis-testing.md).
#
# Writes to .scratch/dist/: the viewer with its licences and menu entry, and the
# source it was built from (GPLv3, section 6: whoever gets the viewer gets
# its source). The paths of this PC, and with them the name of its user, are
# left out of the program; the script stops if one is still there.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD

if [ -n "$(git status --porcelain)" ]; then
    echo "Commit first: the source archive must be what the viewer is built from." >&2
    exit 1
fi

cargo_home=${CARGO_HOME:-$HOME/.cargo}
rust=$(rustc --print sysroot)
# the last prefix that matches wins
export RUSTFLAGS="--remap-path-prefix=$HOME=/home --remap-path-prefix=$cargo_home=/cargo --remap-path-prefix=$rust=/rust --remap-path-prefix=$root=/borailis"
map="-ffile-prefix-map=$HOME=/home -ffile-prefix-map=$cargo_home=/cargo -ffile-prefix-map=$root=/borailis"
export CFLAGS="${CFLAGS:-} $map" CXXFLAGS="${CXXFLAGS:-} $map"
cargo build --release --locked -p aurora-viewer

version=$(target/release/aurora-viewer --version | awk '{print $2}')
name="BorAIlis-$version-linux-x64"
dist=.scratch/dist
out="$dist/$name"
rm -rf "$out"
mkdir -p "$out/assets"
strip --strip-debug -o "$out/borailis" target/release/aurora-viewer
if grep -aqF "$HOME" "$out/borailis"; then
    echo "The program still names $HOME:" >&2
    strings -n 6 "$out/borailis" | grep -F "$HOME" | sort | uniq -c | sort -rn | head -5 >&2
    exit 1
fi
cp assets/borailis/borailis-logo-256.png "$out/borailis.png"
cp LICENSE NOTICE.md THIRD-PARTY-LICENSES.md "$out/"
# the licences of the fonts, emoji and dictionaries inside the program
git ls-files 'assets/*LICENSE*' 'assets/dictionaries/README.md' | while read -r f; do
    install -D -m 644 "$f" "$out/$f"
done
cat > "$out/README.txt" <<TXT
BorAIlis $version

A modified version of Aurora Viewer (github.com/Aurora-Viewer/Aurora-Viewer).
It is not made, endorsed or supported by the Aurora Viewer team, nor by
Linden Lab. Free software under the GNU GPL, version 3 or later (LICENSE);
its source is in $name-source.tar.gz, given with this archive.

Start it with ./borailis. The agent needs Ibasho
(github.com/studio-quire/ibasho), a Claude account and an avatar flagged as
a scripted agent, all your own.
TXT
tar -C "$dist" -czf "$dist/$name.tar.gz" "$name"
git archive --format=tar.gz --prefix="$name-source/" -o "$dist/$name-source.tar.gz" HEAD
rm -rf "$out"
ls -lh "$dist/$name.tar.gz" "$dist/$name-source.tar.gz"

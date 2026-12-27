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

if strip --strip-debug -o /dev/stdout target/release/aurora-viewer | grep -aqF "$HOME"; then
    echo "The program still names $HOME:" >&2
    strings -n 6 target/release/aurora-viewer | grep -F "$HOME" | sort | uniq -c | sort -rn | head -5 >&2
    exit 1
fi
archive=$(scripts/borailis-dist.sh linux target/release/aurora-viewer .scratch/dist)
name=$(basename "$archive" -linux.tar.gz)
git archive --format=tar.gz --prefix="$name-source/" -o ".scratch/dist/$name-source.tar.gz" HEAD
ls -lh .scratch/dist/"$name"*

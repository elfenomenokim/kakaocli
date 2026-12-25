#!/bin/sh
# Installs katokbridge for this Mac into ~/.local/bin (or $KATOKBRIDGE_DIR).
#   curl -fsSL https://raw.githubusercontent.com/elfenomenokim/katokbridge/main/install.sh | sh
set -eu
repo=https://github.com/elfenomenokim/katokbridge
dir=${KATOKBRIDGE_DIR:-$HOME/.local/bin}

[ "$(uname -s)" = Darwin ] || { echo "This script is for macOS. On Linux: cargo install katokbridge --locked" >&2; exit 1; }
# The hardware, not the shell: a shell under Rosetta calls an Apple chip x86_64.
if [ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" = 1 ]; then arch=arm64; else arch=x86_64; fi

tag=${KATOKBRIDGE_VERSION:-$(curl -fsSLI -o /dev/null -w '%{url_effective}' "$repo/releases/latest" | sed 's#.*/##')}
version=${tag#v}
name=katokbridge-$version-macos-$arch.tar.gz
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

echo "Downloading katokbridge $version ($arch)"
curl -fsSL -o "$tmp/$name" "$repo/releases/download/v$version/$name"
curl -fsSL -o "$tmp/sums" "$repo/releases/download/v$version/katokbridge-$version-macos-SHA256SUMS.txt"
(cd "$tmp" && grep " $name\$" sums | shasum -a 256 -c - >/dev/null) || { echo "Checksum does not match; nothing was installed" >&2; exit 1; }

tar -xzf "$tmp/$name" -C "$tmp"
mkdir -p "$dir"
mv -f "$tmp/katokbridge" "$dir/katokbridge"
# Scripts written for the old name keep working.
[ ! -e "$dir/kakaocli" ] || ln -sf katokbridge "$dir/kakaocli"

echo "Installed: $dir/katokbridge"
"$dir/katokbridge" --version
case ":$PATH:" in
  *":$dir:"*) ;;
  *) echo "Add it to your PATH, then open a new terminal:"
     echo "  echo 'export PATH=\"$dir:\$PATH\"' >> ~/.zshrc" ;;
esac

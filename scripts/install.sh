#!/bin/sh
# Installs Mahito on macOS and Linux from a release: `ma`, and the add-in if Autodesk Fusion is there.
# Running it again upgrades. scripts/install.ps1 does the same on Windows.
#
#   MAHITO_VERSION=v0.1.0   another release than the latest
#   MAHITO_ARCHIVE=file     a downloaded mahito-....tar.gz instead of a release
#   MAHITO_PREFIX=dir       another place than ~/.local
#   MAHITO_NO_FUSION=1      leave Fusion alone
set -eu

repo=scentronix/mahito
version=${MAHITO_VERSION:-}
prefix=${MAHITO_PREFIX:-$HOME/.local}

die() { echo "error: $*" >&2; exit 1; }

fetch() {
  if [ -n "$version" ]; then from=download/$version; else from=latest/download; fi
  curl -fsSL "https://github.com/$repo/releases/$from/$1" -o "$tmp/$1" ||
    die "$1 cannot be downloaded. Is there a connection to github.com${version:+, and a release $version}?"
}

# All of it is read before any of it runs: a download that breaks off does nothing.
main() {
  archive=mahito-macos-arm64.tar.gz
  case "$(uname -s) $(uname -m)" in
    "Darwin arm64") ;;
    "Linux x86_64") archive=mahito-linux-x64.tar.gz ;;
    "Linux aarch64" | "Linux arm64") archive=mahito-linux-arm64.tar.gz ;;
    Linux*) die "there is no release for Linux on $(uname -m). The README says how to build from source." ;;
    # A shell that itself runs under Rosetta says x86_64.
    "Darwin x86_64") [ "$(sysctl -n hw.optional.arm64 2>/dev/null)" = 1 ] ||
      die "there is no release for Macs with an Intel processor. The README says how to build from source." ;;
    *) die "this installs on macOS and Linux. The README says how to install elsewhere." ;;
  esac

  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  if [ -n "${MAHITO_ARCHIVE:-}" ]; then
    cp "$MAHITO_ARCHIVE" "$tmp/$archive"
  else
    echo "Downloading Mahito ${version:-(latest)}"
    fetch "$archive"
    fetch SHA256SUMS
    # Not every Linux has shasum.
    if command -v shasum >/dev/null; then sum="shasum -a 256"; else sum=sha256sum; fi
    (cd "$tmp" && grep " $archive\$" SHA256SUMS | $sum -c - >/dev/null) ||
      die "$archive is not the file that was released. Nothing was installed."
  fi
  mkdir "$tmp/files"
  tar -xzf "$tmp/$archive" -C "$tmp/files"
  "$tmp/files/ma" --version >/dev/null || die "this ma does not run here. Nothing was installed."

  # Moved, not written over: a `ma` that is running keeps the one it started from.
  mkdir -p "$prefix/bin"
  prefix=$(CDPATH="" cd "$prefix" && pwd)
  mv -f "$tmp/files/ma" "$prefix/bin/ma"
  if [ -f "$tmp/files/_mahito.abi3.so" ]; then
    mkdir -p "$prefix/lib/mahito"
    mv -f "$tmp/files/_mahito.abi3.so" "$prefix/lib/mahito/_mahito.abi3.so"
  fi
  echo "Installed $("$prefix/bin/ma" --version) in $prefix/bin"

  if [ -z "${MAHITO_NO_FUSION:-}" ] && [ -d "$HOME/Library/Application Support/Autodesk/Autodesk Fusion 360/API" ]; then
    echo
    "$prefix/bin/ma" install || echo "Fusion's add-in was not installed. 'ma install' tries again." >&2
  fi

  case ":$PATH:" in *":$prefix/bin:"*) return ;; esac
  echo
  line="export PATH=\"$prefix/bin:\$PATH\""
  # A new terminal is a login shell on macOS and usually not on Linux, so it reads another file on each.
  case "$(uname -s) ${SHELL:-}" in
    Linux*/zsh) profile=${ZDOTDIR:-$HOME}/.zshrc ;;
    Linux*/bash) profile=$HOME/.bashrc ;;
    */zsh) profile=${ZDOTDIR:-$HOME}/.zprofile ;;
    */bash)
      # Bash reads the first of these that is there, and no other.
      profile=$HOME/.bash_profile
      for other in "$HOME/.profile" "$HOME/.bash_login" "$HOME/.bash_profile"; do
        [ ! -f "$other" ] || profile=$other
      done
      ;;
    *) profile= ;;
  esac
  if [ -n "$profile" ] && grep -qsF "$line" "$profile"; then
    echo "Open a new terminal to use ma."
  elif [ -n "$profile" ] && { printf '\n# Mahito\n%s\n' "$line" >>"$profile"; } 2>/dev/null; then
    echo "Added $prefix/bin to your PATH in $profile. Open a new terminal to use ma."
  else
    echo "Put $prefix/bin on your PATH to use ma:"
    echo "  $line"
  fi
}

main

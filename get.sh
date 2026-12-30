#!/bin/sh
# Install Zinad, or update it to the newest release:
#   curl -fsSL https://raw.githubusercontent.com/itsjustVi/zinad/main/get.sh | sh
#
# Arch-based systems get the ready-made package. Others build it from source.
set -eu

repo=https://github.com/itsjustVi/zinad

die() {
    echo "zinad: $*" >&2
    exit 1
}

have() {
    command -v "$1" >/dev/null 2>&1
}

fetch() {
    curl -fsSL --retry 3 -o "$2" "$1" || die "couldn't download $1"
}

install_package() {
    fetch "$repo/releases/latest/download/SHA256SUMS" "$tmp/SHA256SUMS"
    pkg=$(sed -n 's/^[0-9a-f]\{64\}  \(zinad-[0-9A-Za-z._-]*-x86_64\.pkg\.tar\.zst\)$/\1/p' "$tmp/SHA256SUMS")
    [ -n "$pkg" ] || die "the newest release has no package, see $repo/releases"
    echo "Downloading $pkg"
    fetch "$repo/releases/latest/download/$pkg" "$tmp/$pkg"
    (cd "$tmp" && sha256sum --quiet -c SHA256SUMS) || die "the download is damaged, try again"

    if [ "$(id -u)" = 0 ]; then root=
    elif have sudo; then root=sudo
    elif have doas; then root=doas
    else die "sudo or doas is needed to install the package"
    fi
    # This script may itself be coming in on stdin, so ask on the terminal.
    if (: </dev/tty) 2>/dev/null; then
        $root pacman -U "$tmp/$pkg" </dev/tty
    else
        $root pacman -U --noconfirm "$tmp/$pkg"
    fi

    # A copy made by install.sh would be opened instead of the package.
    if [ -e "$HOME/.local/bin/zinad" ]; then
        data="${XDG_DATA_HOME:-$HOME/.local/share}"
        echo
        echo "An older copy from install.sh is still there and hides the new one. To remove it:"
        echo "  rm -f ~/.local/bin/zinad '$data/zinad/fix.so' '$data/applications/io.github.zinad.Zinad.desktop'"
    fi
    echo "Installed. Open Zinad from your app menu, or run: zinad"
}

build_from_source() {
    [ "$(id -u)" != 0 ] || die "run this as your normal user, not as root"
    missing=
    for tool in cargo cc pkg-config tar; do
        have "$tool" || missing="$missing $tool"
    done
    if have pkg-config; then
        pkg-config --atleast-version=4.18 gtk4 || missing="$missing gtk4>=4.18(development files)"
        pkg-config --atleast-version=1.7 libadwaita-1 || missing="$missing libadwaita>=1.7(development files)"
    fi
    if have cargo; then
        minor=$(cargo --version | sed -n 's/^cargo 1\.\([0-9]*\)\..*/\1/p')
        [ "${minor:-92}" -ge 92 ] || missing="$missing rust>=1.92"
    fi
    [ -z "$missing" ] || die "install these first, then try again:$missing"

    tag=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "$repo/releases/latest") || die "couldn't reach GitHub"
    tag=${tag##*/}
    echo "Building Zinad $tag, this takes a few minutes"
    fetch "$repo/archive/refs/tags/$tag.tar.gz" "$tmp/zinad.tar.gz"
    mkdir "$tmp/src"
    tar -xzf "$tmp/zinad.tar.gz" -C "$tmp/src" --strip-components=1
    "$tmp/src/install.sh"
}

# In a function, so a download that is cut short runs nothing.
main() {
    have curl || die "curl is needed"
    [ "$(uname -s)-$(uname -m)" = Linux-x86_64 ] || die "only 64-bit x86 Linux is supported"
    # Not /tmp: a build can be larger than the memory it lives in.
    cache="${XDG_CACHE_HOME:-$HOME/.cache}"
    mkdir -p "$cache"
    tmp=$(mktemp -d "$cache/zinad-install.XXXXXX")
    trap 'rm -rf "$tmp"' EXIT
    trap 'exit 1' HUP INT TERM

    # shellcheck disable=SC1091
    system=$(. /etc/os-release 2>/dev/null && echo "${ID:-} ${ID_LIKE:-}") || system=
    case " $system " in
        *" steamos "*) die "SteamOS doesn't allow installing packages like this" ;;
        *" arch "*) install_package ;;
        *) build_from_source ;;
    esac
}

main "$@"

#!/bin/sh
# Build Zinad and install it for the current user.
set -eu
cd "$(dirname "$0")"
cargo build --release
share="${XDG_DATA_HOME:-$HOME/.local/share}"
id=io.github.zinad.Zinad
install -Dm755 target/release/zinad "$HOME/.local/bin/zinad"
install -Dm644 "data/$id.svg" "$share/icons/hicolor/scalable/apps/$id.svg"
# Launchers keep icons in memory by name, so a changed icon needs a new name to show up.
icon="zinad-$(sha256sum "data/$id.svg" | cut -c1-8)"
for old in "$share"/icons/hicolor/scalable/apps/zinad-????????.svg; do rm -f "$old"; done
install -m644 "data/$id.svg" "$share/icons/hicolor/scalable/apps/$icon.svg"
if [ -f "$share/icons/hicolor/icon-theme.cache" ]; then
    gtk4-update-icon-cache -qtf "$share/icons/hicolor" 2>/dev/null || true
fi
# Fix.so copies this file into games.
if [ -f data/fix.so ]; then install -Dpm644 data/fix.so "$share/zinad/fix.so"; fi
install -d "$share/applications"
# Menus don't always have ~/.local/bin in PATH, so point at the file itself.
sed "s|^Exec=.*|Exec=$HOME/.local/bin/zinad|; s|^Icon=.*|Icon=$icon|" "data/$id.desktop" > "$share/applications/$id.desktop"
echo "Installed. Open Zinad from your app menu, or run: zinad"

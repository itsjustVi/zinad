#!/bin/sh
# Offscreen interface test against a throwaway copy of the Steam config.
# Usage: tests/ui.sh <walkthrough|light_and_narrow|proton_change|fix_so|copy_options|app_id|online_fix|themes> [folder for screenshots]
set -eu
cd "$(dirname "$0")/.."
real=$(readlink -f "$HOME/.steam/steam")
box=$(mktemp -d)
display=$((100 + $$ % 800))
gtk4-broadwayd --unixsocket "$box/web" ":$display" >/dev/null 2>&1 &
server=$!
trap 'kill $server 2>/dev/null; rm -rf "$box"' EXIT
for f in "$real"/userdata/[1-9]*/config; do
  user=$(basename "$(dirname "$f")")
  mkdir -p "$box/steam/userdata/$user/config"
  cp -p "$f/localconfig.vdf" "$f/compat.vdf" "$box/steam/userdata/$user/config/"
done
# Everything the app can write to is a copy; game folders and saves are made up.
apps="$box/steam/steamapps"
mkdir -p "$apps/common" "$box/steam/config" "$box/steam/logs" "$box/data/zinad"
cp -p "$real/config/config.vdf" "$box/steam/config/"
ln -s "$real"/steamapps/*.acf "$apps/"
# Real Proton builds, but empty folders for the games.
for f in "$real"/steamapps/*.acf; do
  dir=$(sed -n 's/.*"installdir"[[:space:]]*"\(.*\)"/\1/p' "$f")
  case "$dir" in
    "") ;;
    Proton*|Steam*) ln -sfn "$real/steamapps/common/$dir" "$apps/common/$dir" ;;
    *) mkdir -p "$apps/common/$dir" ;;
  esac
done
# Hades starts in a folder of its own. The fix is a stand-in, never the real one.
mkdir -p "$apps/common/Hades/x64Vk"
echo "[2026-01-01 00:00:00] chdir \"$apps/common/Hades/x64Vk/\"" > "$box/steam/logs/console-linux.txt"
echo "stand-in" > "$box/data/zinad/fix.so"
ln -s "$real/appcache" "$real/compatibilitytools.d" "$box/steam/"
# Ratings as Zinad remembers them; tests never ask the site.
mkdir -p "$box/cache/zinad/ratings"
echo '{"tier":"gold","total":768}' > "$box/cache/zinad/ratings/1145360.json"
echo '{"tier":"native","total":306}' > "$box/cache/zinad/ratings/108600.json"
echo '{"tier":"platinum","total":1163}' > "$box/cache/zinad/ratings/632360.json"
# Online Fix fixtures: a password-protected archive for one Proton game only.
fixture="$box/onlinefix-fixture"
mkdir -p "$fixture"
if command -v 7z >/dev/null 2>&1; then
  mkdir -p "$fixture/src/Nuts/Binaries/Win64"
  printf 'fix\n' > "$fixture/src/Nuts/Binaries/Win64/OnlineFix.ini"
  printf 'fix api\n' > "$fixture/src/steam_api64.dll"
  (cd "$fixture/src" && 7z a -tzip -p'online-fix.me' "$fixture/Cuphead.rar" . >/dev/null)
  rm -rf "$fixture/src"
fi
for id in 1145360 632360; do
  pfx="$apps/compatdata/$id/pfx"
  mkdir -p "$pfx/drive_c/users/steamuser/Saved Games"
  echo "level 9" > "$pfx/drive_c/users/steamuser/Saved Games/slot1.sav"
  echo "progress" > "$pfx/user.reg"
  echo "11.0-100" > "$apps/compatdata/$id/version"
done
sleep 0.5
[ -z "${2:-}" ] || export ZINAD_SHOTS="$2"
ZINAD_STEAM_ROOT="$box/steam" XDG_CONFIG_HOME="$box/config" XDG_DATA_HOME="$box/data" XDG_CACHE_HOME="$box/cache" \
ZINAD_ONLINE_FIX_FIXTURE="$fixture" GSK_RENDERER=cairo \
GDK_BACKEND=broadway BROADWAY_DISPLAY=":$display" GSETTINGS_BACKEND=memory \
  timeout 60 cargo test --quiet "$1" -- --ignored --nocapture --test-threads=1

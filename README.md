# Zinad

> [!WARNING]
> **Zinad is very, very new.** Call it alpha, beta, whatever: expect a lot of problems.
> If something breaks, please [open an issue](https://github.com/itsjustVi/zinad/issues).

Just a stupid app for lazy people who don't want to write Steam launch options.

Pick a game, flip a switch, done. Works with Proton games and native Linux games, in English and
Arabic. Zinad (زناد) is Arabic for *trigger*.

[![Zinad video: press to download it](docs/video.webp)](https://github.com/itsjustVi/zinad/raw/main/docs/zinad.mp4)

Press it to download the whole video, with sound (9 MB).

## How it looks

The window takes its art and colour from the game you pick. Whatever is on lights up.

![Hades with performance mode on](docs/hades.webp)

| | |
|---|---|
| ![Risk of Rain 2 with the FPS overlay on](docs/risk.webp) | ![Project Zomboid, a native Linux game](docs/native.webp) |
| ![Cyberpunk 2077, in Arabic](docs/arabic.webp) | ![Kingdom Hearts, in light mode](docs/light.webp) |

## Themes

**Theme**, at the bottom of the game list, changes the look right away:

- **Zinad**: the usual one, coloured by the game you pick. Follows your light or dark setting.
- **Neon**, **Aurora**, **Desert** and **Sakura**: each has its own scene and colours, and repaints the
  game's art to match.
- **Black**: pure black, for OLED screens, still coloured by the game.

| | |
|---|---|
| ![The Neon theme](docs/neon.webp) | ![The Aurora theme](docs/aurora.webp) |
| ![The Desert theme](docs/desert.webp) | ![The Sakura theme](docs/sakura.webp) |

## Fast

Made in Rust.

| | |
|---|---|
| Opens in | about 0.24 seconds |
| Closes in | about 0.04 seconds |
| Memory while open | about 124 MB |
| App size | 2 MB |

Measured with version 0.2.0 (closing: 0.1.1) on an i7-14700F and an RTX 5070, with 38 games and tools installed. The
first start after a reboot is slower. Some system monitors show about 217 MB, because they also count
libraries shared with other apps.

## Install

    curl -fsSL https://raw.githubusercontent.com/itsjustVi/zinad/main/get.sh | sh

Run the same line again to update.

- **Arch, CachyOS and similar**: installs a ready-made package with `pacman`. Remove it with
  `sudo pacman -R zinad`.
- **Other distros**: builds it for your user. Needs Rust 1.92+, GTK 4.18+ and libadwaita 1.7+.

Don't want to pipe a script into `sh`? Download the package from
[Releases](https://github.com/itsjustVi/zinad/releases) and run `sudo pacman -U` on it, or clone
this repository and run `./install.sh`.

## How changes are saved

- **Steam closed**: written to `localconfig.vdf`. The previous version is kept next to it as
  `localconfig.vdf.zinad-backup`.
- **Steam open, with its debugging port on** (the `.cef-enable-remote-debugging` file in the
  Steam folder): applied inside Steam right away, no restart.
- **Steam open, without that port**: Steam would overwrite the file when it closes, so the app
  asks to restart Steam first.

## Play and ProtonDB

**Play** saves your options first, then starts the game through Steam.

The badge next to it is the game's rating on [ProtonDB](https://www.protondb.com). Press it to open the
game's page and see which settings work best for other players. Games with a Linux version on the Steam
store show as Native, like on the site. Zinad asks ProtonDB and the Steam store only about the game you
are looking at, sends nothing but its public Steam number, and remembers the answer for three days.
This needs `curl`.

## Online Fix

![Online Fix installed in Cuphead](docs/onlinefix.webp)

> [!CAUTION]
> **Don't use it in any game with anti-cheat.**
> Online Fix files come from [online-fix.me](https://online-fix.me), a third-party site.

For Proton games, the button with the blue gear icon next to the ProtonDB rating looks for the game's
multiplayer fix on online-fix.me by its exact title. If there is none, it reads **Online Fix
unavailable**. Otherwise, pressing it downloads the game's `Fix Repair` archive (password
`online-fix.me`), checks the archive for unsafe paths and links, backs up any game files it replaces,
copies the fix into the game's folder, and adds `WINEDLLOVERRIDES="winmm=n,b"` to the launch options
while keeping your other options and overrides. The fix is ready to play straight away.

Pressing it again puts back the game files it replaced unless you changed them, removes the files it
added (including `OnlineFix.ini`, which the fix edits while running), and takes out that `winmm`
entry. Files you changed yourself are not overwritten, and the game must be closed while changing it.
Zinad refuses archives with unsafe paths or links, and backs out cleanly if installing fails. This
needs `curl` and `7z`.

## Changing the Proton version

Lists the Proton builds installed on this PC and sets one per game, the same way Steam's own
Compatibility setting does. Native Linux games are left alone: moving them to Proton would
download another version of the game that looks for its saves somewhere else.

- Before every change the game's saves and registry are copied to
  `~/.local/share/zinad/saves/<game id>/`. **Restore saves** puts one back. If the copy fails, Proton is not changed.
- When a third backup is made, counting all games together, the older two are deleted. The only
  backup of a game that has not been started since is kept until it has been.
  **Clear old saves** deletes every backup.
- Moving to an **older** Proton asks first. Proton then recreates the game's Windows registry,
  where some games keep settings or progress. Save files stay.

## Copying options to other games

**Copy to other games** adds the ticked options to every game you pick and leaves the rest of their
options alone. Mod and game-argument options start unticked, Proton options are skipped for native
Linux games, and Undo puts everything back.

## Fix.so

> [!CAUTION]
> **Don't use it if you don't know what it is.**
> **Don't use it in any game with anti-cheat.**

One switch, for Linux and Proton games. It copies Zinad's `fix.so` into the game's
folder and adds `LD_AUDIT=./fix.so`. Some games start in a folder inside their main one, which Zinad
reads from Steam's log after the first start; those get a copy in both. Turning it off deletes only
the copies Zinad made. A `fix.so` you put there yourself is never replaced or deleted.

## App ID

![The App ID switch next to Fix.so, turned on](docs/appid.webp)

> [!CAUTION]
> **Don't use it in any game with anti-cheat.**

The switch next to Fix.so makes Steam see a game under another App ID, for testing. It starts
with 480, which is Spacewar, Valve's test game; type any other number in the box. Turning it off
brings back the game's own ID.

- **Proton games** need no launch option. The number is kept as `SteamAppId` in the game's own registry
  (`user.reg`), and turning it off takes that one line out again. Close the game before changing it,
  and start a new game once first so Proton makes its folder.
- **Native Linux games** have no such place, so the switch adds `SteamAppId=480` to their launch options
  and takes it out again.
- **SLSsteam**: if SLSsteam is installed, the game is also added to its `FakeAppIds` map in
  `~/.config/SLSsteam/config.yaml` (and taken out again when turned off). That makes Steam itself
  treat the game as Spacewar for ownership checks, presence, matchmaking and tickets. The rest of the
  file is left untouched.
- Achievements of the real game don't count while it is on.

## Credits
- [yesyes0649](https://github.com/yesyes0649): for steamnetsock-patch

## Adding an option

Add one entry to `OPTIONS` in `src/options.rs`.

## Tests

    cargo test                       # parser, config editor, catalogue
    tests/ui.sh walkthrough          # real window, offscreen, on a copy of your config
    tests/ui.sh light_and_narrow
    tests/ui.sh copy_options         # copying options between games, and undo
    tests/ui.sh fix_so               # copying and removing, with a stand-in file
    tests/ui.sh app_id               # another App ID, on a made-up registry
    tests/ui.sh online_fix           # installing and removing an Online Fix, on a local archive
    tests/ui.sh themes               # every theme, and the list to pick from
    tests/ui.sh proton_change        # version picker, backups and restore, on made-up saves

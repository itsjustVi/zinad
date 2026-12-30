# Zinad

> [!WARNING]
> **Zinad is very, very new.** Call it alpha, beta, whatever: expect a lot of problems.
> If something breaks, please [open an issue](https://github.com/itsjustVi/zinad/issues).

Zinad (زناد) is Arabic for *trigger*.

Switch Steam launch options on and off for each installed game, in English and Arabic.
Works with Proton games and native Linux games.

    ./install.sh

Needs GTK 4.18+, libadwaita 1.7+ and Rust.

## How changes are saved

- **Steam closed**: written to `localconfig.vdf`. The previous version is kept next to it as
  `localconfig.vdf.zinad-backup`.
- **Steam open, with its debugging port on** (the `.cef-enable-remote-debugging` file in the
  Steam folder): applied inside Steam right away, no restart.
- **Steam open, without that port**: Steam would overwrite the file when it closes, so the app
  asks to restart Steam first.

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

One switch, for Linux and Proton games. It copies `~/.local/share/zinad/fix.so` into the game's
folder and adds `LD_AUDIT=./fix.so`. Some games start in a folder inside their main one, which Zinad
reads from Steam's log after the first start; those get a copy in both. Turning it off deletes only
the copies Zinad made. A `fix.so` you put there yourself is never replaced or deleted.

To update it, replace `data/fix.so` and run `./install.sh`. Games get the new one the next time
their options are saved.

## Adding an option

Add one entry to `OPTIONS` in `src/options.rs`.

## Tests

    cargo test                       # parser, config editor, catalogue
    tests/ui.sh walkthrough          # real window, offscreen, on a copy of your config
    tests/ui.sh light_and_narrow
    tests/ui.sh copy_options         # copying options between games, and undo
    tests/ui.sh fix_so               # copying and removing, with a stand-in file
    tests/ui.sh proton_change        # version picker, backups and restore, on made-up saves

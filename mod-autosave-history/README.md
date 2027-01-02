# Autosave History

The game keeps exactly one autosave and overwrites it every time. If something went wrong an hour ago, the autosave went wrong with it. With this mod you get the last five autosaves, one for every month in the game, and a quicksave on F9.

| In the list | What it is |
|---|---|
| `AUTO` | The newest autosave, as always |
| `AUTO-1` to `AUTO-4` | The ones before it, `AUTO-1` is the youngest |
| `AUTO-1414-09` | The first autosave of September 1414 |
| `QUICK` | The last quicksave |
| `QUICK-1` to `QUICK-4` | The ones before it |

All of them are normal savegames. You load them in the menu of the game, and they work without the mod.

**Why the months?** Five autosaves at an interval of three minutes are a quarter of an hour. That helps against a lost battle, but not against a mistake you notice half a year later.

## Installation

Close the game, place `autosave_history.dll` and `autosave_history.ini` in the modloader's `mods` folder and start the game through the modloader. Without the `.ini` file, the mod uses the values below. Remove both files to uninstall the mod. Your savegames stay.

The autosave has to be switched on in the options of the game.

## Settings

In `mods\autosave_history.ini`, read when the game starts:

| Setting | Default | Values |
|---|---|---|
| `history` | 5 | Autosaves to keep, the newest included: 1 to 20. Counts for the quicksaves as well |
| `months` | 12 | Monthly autosaves to keep: 0 to 120, 0 turns them off |
| `interval` | 0 | Minutes between two autosaves: 1 to 60. 0 leaves the choice to the options of the game |
| `quicksave` | F9 | F1 to F4, F9 to F11 or `off`. The other F keys belong to the game |

With `interval`, it does not matter which number of minutes is chosen in the options. "Off" still means off.

## Good to know

- Older savegames are only moved and never touched otherwise. Your own savegames are left alone, unless you give them one of the names above.
- All games in the same folder share the autosaves, as they always did. The oldest monthly autosave is the one that was saved first, not the one with the lowest year.
- If you load an older savegame and play on, the months you play again replace the old ones.
- The quicksave works in the single player game and in the campaign. In multiplayer it would save on the computers of all players, so there it does nothing. Sea battles have no quicksave, because the game does not save there either.
- There is no key for loading.

## How the original works

The autosave is an operation like every other order in the game, and its name is part of it:

```text
; 0x546620, in the main loop of a running game
5466ea  mov  [op], 0xc2             ; save
5466f2  mov  [op + 4], -1           ; sent by nobody, so an autosave
5466fa  mov  [op + 8], 4f545541h    ; "AUTO". Up to 12 characters fit.
54670a  call 54aa70                 ; into the queue
```

The function that writes the files is `0x5472f0`. It opens `AUTO.pat` for writing first, which empties it, and only then starts to pack the game. So while the game saves, there is no valid autosave at all. If it crashes at that moment, the old one is gone, and the new one never existed. The `.pst` file comes second.

The function also returns 0 for "saved" when it could not open or write the file. The mod therefore looks at the files: a savegame counts when both of them are there and not empty.

## What the mod changes

| Address | Original | Patch |
|---|---|---|
| `0x5469d7` | `call 0x5472f0` | moves the older savegames first, calls the original, then tidies up |
| `0x546898` | `call 0x546620` | calls the original, then looks at the quicksave key |
| `0x549bc3`, `0x549bd0`, `0x549bdd`, `0x549bea`, `0x549bf7` | 3, 5, 10, 15 and 30 minutes in milliseconds | `interval`, only if it is set |

1. `AUTO` becomes `AUTO-1`, `AUTO-1` becomes `AUTO-2` and so on. Nothing is deleted yet.
2. The game saves `AUTO`.
3. If that worked, the one savegame too many is removed. If not, `AUTO-1` becomes `AUTO` again.

After a crash in step 2, the last good autosave is `AUTO-1`. The broken rest does not enter the history.

The quicksave sends the same operation with the name `QUICK`. The key comes from the key table of the game at `0x6dcbc0`, and F9 is not used anywhere in its code.

The mod compares the code first. With another version of the game it does nothing.

## Tests

`cargo test` plays through the history with real files: full and with gaps, a game that does not save or only half, the rest of a crash, a locked file, a change of the month and an older savegame that is loaded again.

In the game (GOG version, together with 24 other mods), with a savegame of 1,600 ships and an interval of one minute:

- Autosaves, monthly autosaves and quicksaves appeared in the list of the game with the right names and in the right order. A monthly autosave was loaded and played on.
- One press of F9 is one quicksave, even if the key is held down.
- With a blocked file, the message was "The quicksave failed.", and the older quicksaves were still there.
- The picture stood still for about 30 ms longer than usual during a quicksave. An interval of one minute is no problem.

Not tested: multiplayer, the campaign and the Steam version.

## Build

```powershell
cargo test --target=i686-pc-windows-msvc -p mod-autosave-history
cargo build --release -p mod-autosave-history
```

The DLL is in `target/i686-pc-windows-msvc/release/`.

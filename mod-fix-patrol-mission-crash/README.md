# Patrol mission crash fix

Opening personal letters in Patrician III 1.1 can crash the game after accepting a patrol. Any redraw of the mailbox can trigger it, even when you open a different letter.

[Issue #1 on onethree7/p3-lib](https://github.com/onethree7/p3-lib/issues/1) traces the bad town ID from the English mission script to the text pointer in the crash dump. It includes the disassembly, screenshots and reproduction steps.

## Installation

With the game closed, put `fix_patrol_mission_crash.dll` in the existing P3Modding modloader's `mods` directory. Remove the earlier `fix_patrol_crash.dll` test build if present. Start the game through the modloader.

The mod checks both patch sites against the 1.1 executable layout. It makes its changes in memory and leaves the executable, archives and save files untouched. Remove the DLL to uninstall.

## What changes

The English `missions_addon/patrouille.p2m` allocates 25 variable slots but reads slot 131 for the town in the letter heading. The mod changes the operand at `0x27E` from `0x83` to `0x0C`, matching slot 12 in the German mission. The next destination in the letter body still comes from slot 0.

For existing letters, the mailbox skips the town label if the index is out of range or the name pointer is null. The 1.1b beta also skips town ID 0. This mod keeps it visible because it can be a real town, such as Edinburgh in the test save. If an old letter already contains a wrong but valid town ID, the mod cannot recover the intended town.

## Build and test

Run from the workspace root with the i686 Windows MSVC target installed.

```powershell
cargo test -p mod-fix-patrol-mission-crash
cargo build --release -p mod-fix-patrol-mission-crash
```

The DLL is in `target/i686-pc-windows-msvc/release/`.

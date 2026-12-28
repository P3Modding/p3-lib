# Pirate right-click fix

Right-click a pirate on the sea map and your selected ship or convoy attacks him. Without the mod, the click often just sets a waypoint, even right next to the pirate. In crowded waters you have next to no chance to start a fight yourself.

He must be drawn on the map and within chase range, 110 map pixels at normal sight. If he is further away, the click still sets a waypoint.

## Cause

A left click checks the pirates seen by all of your ships. A right click (`0x44fb40`, button -3) only checks the two sight slots of the selected ship, at ship `+0x50` and `+0x52`. If the pirate is in neither, the caller at `0x449b08` falls through to the waypoint code at `0x455b50`. Pirates often miss these slots:

- Any foreign ship can take a slot, merchants included, and keeps it until it is out of range. With two merchants nearby, a pirate does not get in.
- The scan at `0x50d2b0` looks to the west first, then to the east. Only the western pass skips pirates whose counter at `+0x138` is not zero (`0x50d58e`). Pirates to the west of your ship are therefore usually missed.

The more traffic there is, the worse it gets. In a save with 640 ships, 43 % of the player's ships and convoys at sea had both slots taken by merchants. Of 54 cases with a pirate in chase range, the right click worked in 23, and in none of the 18 with the pirate to the west. Two combat convoys had five pirates in range between them and could not attack any.

The unmodded map only draws pirates that are in a sight slot of one of your ships. `mod-scrollmap-render-all-ships` draws every ship at sea but does not touch the slots, so you see more pirates you cannot attack. The two mods work best together.

The attack order itself (operation `0x0e`, handler `0x538800`) does not use the slots. It only checks the kind of ship and the distance.

## What changes

The mod hooks the call at `0x449b08`. If the game finds no target, the mod looks for drawn pirates the selected ship may chase. It puts them into the ship's sight slots one at a time, runs the game's own click test again and restores the slots right away. The game still checks the exact pixel under the cursor and gives the order itself.

In a convoy, the order goes to the flagship, whichever ship the panel shows.

Sight, computer players, the chase and the battle stay as they are. The mod checks the 1.1 executable before it hooks the call and changes memory only.

## Installation

With the game closed, put `fix_pirate_right_click.dll` in the modloader's `mods` directory. Remove the DLL to uninstall.

## Build and test

```powershell
cargo test -p mod-fix-pirate-right-click
cargo build --release -p mod-fix-pirate-right-click
```

The DLL is in `target/i686-pc-windows-msvc/release/`.

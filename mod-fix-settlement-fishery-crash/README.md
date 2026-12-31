# Settlement fishery crash fix

Patrician III 1.1 can crash some time after you have founded towns. The access violation is at `0x5200d4` (`mov ax, [ecx+2CEh]` with ECX null).

[Issue #2 on onethree7/p3-lib](https://github.com/onethree7/p3-lib/issues/2) has the crash dump values, the disassembly and the history of the bad order in the savegames.

## Cause

When fish is plentiful in a town (`+0x2CC` is at least 900), the routine around `0x4df5e3` orders a fishery there on behalf of the town merchant. It uses the town index as the merchant index and only checks it against the town count. That holds for the 24 original towns. In a founded town the same index belongs to a competitor, who usually has no office there.

The routine looks up that office at `0x4df67e`, gets null and sends the build command anyway. The build command does not check for an office either. When the fishery is finished, the construction tick at `0x51ff30` links it into the owner's office and dereferences null. The order is part of the savegame, so the crash comes back after loading.

## What changes

- Without an office, the routine moves on to its next candidate town.
- If a business, house or warehouse is finished and its owner has no office in the town, the building is removed the way the demolition command does it. This repairs existing saves.

The mod checks the patch sites against the 1.1 executable and changes memory only.

## Installation

With the game closed, put `fix_settlement_fishery_crash.dll` in the modloader's `mods` directory. Remove the DLL to uninstall.

## Build and test

```powershell
cargo test -p mod-fix-settlement-fishery-crash
cargo build --release -p mod-fix-settlement-fishery-crash
```

The DLL is in `target/i686-pc-windows-msvc/release/`.

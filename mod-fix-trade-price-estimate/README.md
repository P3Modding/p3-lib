# Fix Trade Price Estimate

The computer-controlled merchants get their prices wrong as soon as a ware runs low in a town. They add where they should multiply, think the ware is far more expensive than it is, and leave it on the quay. This is a bug fix: one byte, no new AI.

## The bug

Before a ship of the AI loads anything, `0x52f030` estimates what the ware costs here and what it brings there. Every town has four stock limits per ware, and the price depends on where the stock lies between them. There is one branch for each range, and all of them do the same calculation:

`price = lower price + (limit - stock) * (price range) / (limit range)`

Well, almost all of them.

```text
; stock between limit 2 and 3: price from 0.8 down to 0.6
52f27d  fld  [limit_3 - stock]
52f281  fmul [0.8 - 0.6]            ; times. Good.

; stock between limit 1 and 2: price from 1.0 down to 0.8
52f216  fld  [limit_2 - stock]
52f21a  fmul [1.0 - 0.8]            ; times. Still good. We are on a roll.

; stock below limit 1: price from 1.5 down to 1.0
52f309  fld  [limit_1 - stock]
52f30d  fadd [1.5 - 1.0]            ; PLUS. 3,059 units of beer plus half a coin. Ship it.
52f325  fdiv [limit_1 - limit_0]
52f333  fadd [1.0]
```

Adding 0.5 to thousands of units does nothing at all, so the price range is simply lost, and the price climbs to 2.0 times the base price instead of 1.5.

It hits the branch that matters most. Towns eat all day, so stocks below limit 1 are the normal case. In savegames from 1413 and 1414 the average stock was between 57 and 72 % of limit 1.

What the AI expects and what the game then really charges, for a small amount and as a factor of the base price:

| Stock between limit 0 and 1 | AI, original | AI, fixed | Really charged |
|---|---|---|---|
| 90 % | 1.10 | 1.05 | 1.08 |
| 80 % | 1.20 | 1.10 | 1.14 |
| 70 % | 1.30 | 1.15 | 1.20 |
| 60 % | 1.40 | 1.20 | 1.23 |
| 51 % | 1.49 | 1.25 | 1.29 |

The prices themselves were never wrong, neither for the AI nor for the player. Only the estimate was.

## The fix

| Address | Original | Patch |
|---|---|---|
| `0x52f30d` | `d8 44 24 28` `fadd` | `d8 4c 24 28` `fmul` |

The mod compares the bytes first. With another version of the game it does nothing.

It applies to everybody who uses the estimate: the ships of the competitors and of the town traders. The rules by which they choose a town or a ware stay the same.

## Installation

Close the game, place `fix_trade_price_estimate.dll` in the modloader's `mods` folder and start the game through the modloader. Remove the DLL to uninstall the mod. It changes memory only, not the executable or the savegames.

In multiplayer, every player would need the mod. This has not been tested.

## Tests

`cargo test` checks that exactly one byte changes, and that it turns `fadd` into `fmul` with the same operand.

The release DLL was also run in an x86 emulator with the game's own harbour and trading code on savegames from 1413 and 1414. All ships of the competitors traded with each other for 120 days:

| 18 runs, 6 savegames | Original | With the fix |
|---|---|---|
| Profit per ship and day | 736 | 798 |
| Loads delivered per ship and day | 1.77 | 1.92 |

The profit was higher in 15 of 18 runs. For the town traders, goods delivered went up in 5 of 5 savegames.

Sailing times and the recovery of the markets were simulated around the game's code, so take the numbers as a direction, not as a promise.

In the game, the fix ran for five months, from September 1414 to the end of January 1415, without a problem. It ran together with a mod that changes how the competitors choose their towns. Both together brought 42 % more profit per ship than the same months a year earlier. By the emulator, the smaller part of that belongs to this fix.

## TLDR

- **PROBLEM:** the AI adds the price range instead of multiplying with it, and takes scarce goods for much too expensive.
- **FIX:** `fadd` becomes `fmul`. One byte.
- **EXPECTED:** the merchants carry a little more and earn about 8 % more. Nobody turns into a genius.
- **PROVEN:** yes, in the code and against the game's own price function.
- **TESTED:** yes. Unit tests, emulator and five months in the game without a problem. Only multiplayer is untested.

## Build

```powershell
cargo test --target=i686-pc-windows-msvc -p mod-fix-trade-price-estimate
cargo build --release -p mod-fix-trade-price-estimate
```

The DLL is in `target/i686-pc-windows-msvc/release/`.

# Fix Trade Amount Overflow

A town has grain for sale, more than it can ever eat. A computer-controlled merchant sails in, does the maths, runs out of bits and concludes that there is nothing to buy. This is a bug fix: four bytes, no new AI.

## The bug

`0x52f030` tells the AI how much of a ware is worth carrying from one town to another. Towns that already have enough end up in the last part, which splits the remaining amount between the two markets:

`amount = a * b / c`

`a` is the amount still in question, `b` and `c` come from the stock limits of the two towns. All of them are stored in the smallest unit, 2,000 to a load and 200 to a barrel, so six digits are perfectly normal. Six digits times six digits is eleven digits. A 32-bit register ends at 2,147,483,647.

```text
52f39f  mov  eax, ebx
52f3a1  sub  edx, edi
52f3a3  sub  eax, edi
52f3a5  mov  ecx, edx               ; b, six digits
52f3a7  sub  eax, esi
52f3a9  add  eax, ebp               ; a, six digits
52f3ab  imul eax, ecx               ; eleven digits into ten. The rest goes overboard, nobody asks.
52f3ae  sub  ecx, esi
52f3b0  mov  esi, [esp+0x30]
52f3b4  cdq                         ; now carefully extend the garbage to 64 bits
52f3b5  add  ecx, esi               ; c
52f3b7  idiv ecx                    ; and divide all 64 of them. Precision matters.
52f3b9  add  eax, edi
52f3bb  cmp  eax, ebx
52f3bd  jge  52f3cd
52f3bf  mov  eax, [esp+0x38]        ; "not worth it, captain"
```

The sad part: the CPU had the right answer all along. `imul ecx` delivers the full 64 bits in `edx:eax`, exactly where `idiv` wants them. Somebody picked the one form of `imul` that throws the upper half away, and then spent a `cdq` on making up a new one.

### The same thing with numbers

Grain from Rostock to Lübeck, from a savegame of April 1414:

| | Original | Fixed |
|---|---|---|
| `a * b` | 112,377 * 535,255 | 112,377 * 535,255 |
| Result in the registers | 20,808,991 | 60,150,351,135 |
| Divided by `c` = 701,421 | 29 | 85,754 |
| Worth carrying | **nothing** | **42 loads** |

Rostock sits on 180 loads of grain, and the merchant leaves with an empty hold because 60 billion does not fit into 32 bits.

It always errs in the same direction. Cutting off the top can only make the number smaller, so the AI buys too little or nothing, never too much. Nothing crashes either, which is why nobody noticed.

## How often it happens

All pairs of towns and all wares in seven savegames from 1413 and 1414, 141,440 calls:

| | |
|---|---|
| Calls that reach the multiplication | 9,052 |
| of these wrapped around | 2,544 (28 %) |
| of these wrapped so far that the ware is not offered at all | 1,376 |
| Worth carrying in the wrapped cases, original | 12,273 loads |
| Worth carrying in the wrapped cases, fixed | 29,068 loads |

Bricks, timber and grain suffer most, then beer: cheap goods in large piles.

## The fix

| Address | Original | Patch |
|---|---|---|
| `0x52f3ab` | `0f af c1` `imul eax, ecx` | `f7 e9` `imul ecx`, `90` `nop` |
| `0x52f3b4` | `99` `cdq` | `90` `nop` |

```text
52f3ab  imul ecx                    ; edx:eax = a * b. All of it. It was free the whole time.
52f3ad  nop
52f3ae  sub  ecx, esi
52f3b0  mov  esi, [esp+0x30]
52f3b4  nop                         ; edx is fine, leave it alone
52f3b5  add  ecx, esi
52f3b7  idiv ecx
```

`idiv` raises an exception if the result does not fit into 32 bits. It always fits here: `c` is never smaller than `b`, so the result is never larger than `a`.

The mod compares the bytes first. With another version of the game it does nothing.

It applies to everybody who uses the calculation: the ships of the competitors and of the town traders. The rules by which they choose a town or a ware stay the same. Your own ships and the prices are not affected.

## Installation

Close the game, place `fix_trade_amount_overflow.dll` in the modloader's `mods` folder and start the game through the modloader. Remove the DLL to uninstall the mod. It changes memory only, not the executable or the savegames.

In multiplayer, every player would need the mod. This has not been tested.

## Tests

`cargo test` runs the original and the patched instructions on the CPU and compares them with exact arithmetic. It also checks that only these four bytes change.

The release DLL was run in an x86 emulator with the game's own code on the seven savegames above:

- All 141,440 results match exact arithmetic, apart from rounding by one unit at most (1/2,000 of a load).
- The 138,896 results without an overflow are the same as before, down to the last bit.
- For a single trip with the whole amount, by the game's own price functions, the profit went up in 2,508 of the 2,544 wrapped cases, and down in one.

Then all ships of the competitors traded with each other for 120 days:

| 18 runs, 6 savegames | Original | With the fix |
|---|---|---|
| Loads delivered per ship and day | 1.76 | 2.05 |
| Profit per ship and day | 760 | 754 |

So they carry 16 % more, but they do not get richer. What the overflow left on the quay were cheap goods, and the likely reason is that a well-filled market pays the next ship less. The profit was higher in 7 of 18 runs, the amount of goods in all 18. That the merchants choose their towns without looking at the amount is a different story, and not a bug this mod touches.

Sailing times and the recovery of the markets were simulated around the game's code, so take the numbers as a direction, not as a promise.

In the game, the fix ran for three months, from the end of October 1414 to the end of January 1415, without a problem. Its effect cannot be told apart from the usual ups and downs of trade there. The maths is right now, the merchants did not send a thank-you note.

## TLDR

- **PROBLEM:** a multiplication overflows, and the AI thinks that a town with a huge stock has little or nothing to sell.
- **FIX:** keep the 64 bits the CPU calculates anyway. Four bytes.
- **EXPECTED:** about 16 % more goods on the ships of the AI, mostly bricks, timber, grain and beer. No richer competitors.
- **BUG OR DESIGN:** bug. Nobody designs a modulo 2^32 into a grain trade.
- **PROVEN:** yes, in the code and against exact arithmetic.
- **TESTED:** yes. Unit tests, emulator and three months in the game without a problem. Only multiplayer is untested.

## Build

```powershell
cargo test --target=i686-pc-windows-msvc -p mod-fix-trade-amount-overflow
cargo build --release -p mod-fix-trade-amount-overflow
```

The DLL is in `target/i686-pc-windows-msvc/release/`.

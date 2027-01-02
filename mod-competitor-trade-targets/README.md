# Competitor Trade Targets

Your competitors cross half the Baltic with an empty hold, past three towns that would have paid better. With this mod, their ships choose the town they trade with by what they can really carry, how long the trip really takes, and who is already on the way there.

**This changes the AI, it is not a bug fix.** It makes the competitors better merchants and the game harder. They get no money, no goods and no bonus from it.

## How the original works

Every ship of the AI has a base. When it lies there, `0x518ff0` rates all towns, and the best one becomes the target. The ship sails there, sells, buys, comes back, and the next round starts.

The rating is the sum of `margin * weight` over all wares that can be traded with a profit, in both directions:

```text
; 0x518ff0, for every town and every ware
519065  call 52f030                 ; how much of it could be traded, and at which margin?
519078  cmp  eax, 1000              ; less than 5 barrels: not worth it. Fair enough.
519084  jl   5190ff
519088  mov  dl, [ware + 0x673684]  ; 5 barrels or 500? We had the number in EAX a second ago.
5190eb  fmul [margin]               ; margin * weight. Amount: forgotten.
5190f7  fadd [score]                ; there and back, all in one pot
        ...
51910d  fcomp [best]                ; highest score wins. Nobody asked how far it is.
```

Three things are missing:

1. **The amount.** Five barrels count as much as five hundred, and ten wares count ten times even if only one of them fits into the hold.
2. **The time.** A town next door and a town twelve days away are the same to the AI.
3. **The others.** Every ship decides as if it were alone. In a savegame of 1414, 53 of 69 ships would have picked the same town at the same moment.

Ships at sea were 27 % full on the way out and 30 % on the way back, in five savegames from 1413 and 1414. On more than half of the trips out, the hold was less than 10 % full.

### The AI believes that every trip takes one day

There is even a function for the travel time, and it is broken. The game stores the distances between the towns in days. Half of the code has not been told:

```text
; 0x516930 writes the table: whole days
5169b5  sar  eax, 8                 ; 256 ticks are a day. Newcastle - Lübeck: 6.

; 0x516ab0 reads it for the AI: sixteenths of a day
516ad0  shl  eax, 4                 ; 6 days are now 96 ticks. That cog has a warp drive.
516b02  add  eax, 0xff
516b07  sar  eax, 8                 ; round up to days: 1. It is always 1.

; 0x4dc6b0 reads it as well: whole days
4dc790  shl  eax, 8                 ; correct. So somebody knew.
```

**This mod leaves that bug alone on purpose.** The original only uses the travel time to estimate how much the target will have used up until the ship arrives. Fixed on its own, distant towns look more attractive, but the AI still does not know that the way there costs time. The competitors then sail further and earn 25 % less. The mod reads the table itself, and reads it correctly.

## What the mod changes

| Address | Original | Patch |
|---|---|---|
| `0x518c98` | `call 0x518ff0` | calls the mod's choice |

For every town where the ship can trade:

`rating = value of the load there and back / days of the round trip / (1 + other ships trading with this town)`

- **Value of the load:** margin times base price times amount, for what fits into the hold. The wares are taken in the order in which the game loads them afterwards.
- **Days:** the real sailing time for the type of the ship, plus about three days in the two ports.
- **Other ships:** ships of all competitors that trade with this town at the moment.

The town with the highest rating wins. If no trip makes a profit, the ship stays and tries again after a day, as in the original.

What does not change:

- **Town traders** keep the choice of the game. They use the same function, and the supply of your towns depends on them.
- Prices, loading, selling, waiting times and the base of a ship. Once the target is set, the game does everything by itself.
- The 20 % that the AI gets on top when selling and the sixth it saves when buying. Yes, really. And still nothing but air in the hold.

One more trap on the way: the game keeps the allowed towns in a mask with 32 bits. From the 33rd town on there is no bit left, and the check passes even if the market there is closed. The mod asks each town directly.

## Installation

Close the game, place `competitor_trade_targets.dll` in the modloader's `mods` folder and start the game through the modloader. Remove the DLL to uninstall the mod. It changes memory only, not the executable or the savegames, and works with existing savegames from the next decision of each ship on.

It goes well with [fix_trade_price_estimate](https://github.com/onethree7/p3-lib/tree/master/mod-fix-trade-price-estimate), which corrects the prices the AI expects, but does not need it.

In multiplayer, every player would need the mod, because every computer calculates the AI itself. This has not been tested.

## Five months in a real game

Enough theory. The same savegame was played from September 1414 to the end of January 1415 with this mod and [fix_trade_price_estimate](https://github.com/onethree7/p3-lib/tree/master/mod-fix-trade-price-estimate), and compared with the same months a year earlier. Winter against winter, because trade is slow when the sea is cold.

| All twelve competitors | Winter 1413/14, without | Winter 1414/15, with |
|---|---|---|
| **Profit per ship and day** | 688 | **975 (+42 %)** |
| Days to the chosen town | 6.4 to 7.2 | 4.0 to 4.9 |
| Chosen towns at most 3 days away | 6 to 16 % | 36 to 50 % |

The emulator had promised +54 % for both mods together. The Baltic pays a little less than the emulator, as usual.

In the long run, that is about 290 gold per ship and day, or 100,000 per ship and year. For a fleet of 80 ships it adds up to more than 8 million gold a year.

And now the cold water: the ships do not trade at better margins, they trade about 65 % more. The profit comes from the turnover and from the discount the AI gets anyway. They used to have the same discount and carried air.

The profit of the ships was worked out from the game's own statistics and the money of the competitors. It is one savegame, and the competitors also had more offices in the second winter (111 to 114 instead of 74 to 104), so not every single gold piece belongs to the mod.

## What to expect in the game

- Shorter trips, and more goods moved per ship and day.
- More competition for the goods that bring the most, above all near the offices of the competitors.
- Richer competitors. That alone does not make them build more: how often they order ships and found offices is a different matter, see [competitor_expansion](https://github.com/onethree7/p3-lib/tree/master/mod-competitor-expansion).

## Tests

`cargo test` covers the rules in `src/rules.rs`.

The release DLL was also run in an x86 emulator with the code and the memory of a running game, on six savegames from September 1413 to August 1414 with 32 or 33 towns:

- 1,194 decisions of the competitors matched a second, independent implementation of the rules. Nothing but the target of the ship was changed.
- 1,857 decisions of the town traders were identical to the original.

Then all ships of the competitors traded for 120 days, with the game's own harbour and trading code:

| 18 runs, 6 savegames | Original | With the mod | With the price fix as well |
|---|---|---|---|
| Profit per ship and day | 736 | 1045 (+44 %) | 1121 (+54 %) |
| Loads delivered per ship and day | 1.77 | 2.31 (+31 %) | 2.55 (+45 %) |
| Days at sea per trip | 3.9 | 2.7 | 2.6 |
| Loads per day to distant towns | 43 | 58 | 63 |

It was better in 18 of 18 runs, and distant towns (more than 5 days from Lübeck) got more goods, not less.

Sailing times and the recovery of the markets were simulated around the game's code. The recovery was set so that the original ships are as full as in the real savegames. With markets that recover much more slowly, the profit still went up by 18 % in 6 of 6 savegames. How that compares with a real game is shown [above](#five-months-in-a-real-game).

## TLDR

- **PROBLEM:** the AI picks its towns by margin alone. Amount, distance and the other ships do not count.
- **FIX:** value of the load per day, shared with the ships already trading there. Competitors only.
- **EXPECTED:** about a third more goods moved and 40 % more profit per ship. A noticeable opponent, not a cheating one.
- **MEASURED:** 42 % more profit per ship in five months of a real game, together with the price fix.
- **PROVEN:** yes, in the code.
- **TESTED:** yes. Unit tests, emulator and five months in the game without a problem. Only multiplayer is untested.
- **BUG OR DESIGN?** Design. The bug in the travel time sits on top of it and, by accident, does less harm than its fix.

## Build

```powershell
cargo test --target=i686-pc-windows-msvc -p mod-competitor-trade-targets
cargo build --release -p mod-competitor-trade-targets
```

The DLL is in `target/i686-pc-windows-msvc/release/`.

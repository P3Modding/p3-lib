# Event queue overflow fix

Patrician III 1.1 can damage its own event queue once you have founded five or more towns. With eight founded towns, most scheduled events can stop for good, among them loans, the routines of the merchants, and new offices, ships and businesses of the competitors. Ships and trade routes go on, so it is easy to miss.

## Cause

`0x53f8b0` schedules a yearly event (type `0x1f`) and stores a list of towns in it: every town without flag `0x40` (`town+0x2c8`). In the original towns these are the twelve that are not Hanseatic cities. Founded towns do not have the flag either.

An event has 16 bytes of data. The loop at `0x53f91a` does not check this and writes on into the next event, which starts with its due time:

| Founded towns | Entries in the list | Damage to the next event |
|---|---|---|
| up to 4 | up to 16 | none |
| 5 to 7 | 17 to 19 | wrong due time, mostly too early |
| 8 | 20 | due time `0x1f1e1d1c`, thousands of years ahead |

The queue is sorted by due time, and the event loop at `0x4d85c0` stops at the first event that is not due yet. When it reaches the damaged event, everything behind it waits forever. If the next slot is free at that moment, nothing happens, so it can take several years.

The damage is part of the savegame.

## Evidence

**The loop has no limit.** EAX is the new event, its data starts at `+8` and ends at `+0x17`. EDX counts the entries of the list and is never checked, ECX is the town index:

```text
53f91a  xor  esi, esi
53f91c  mov  bl, 0x40
53f91e  mov  edi, [0x6de508]            ; towns
53f924  test byte [esi+edi+0x2c8], bl
53f92b  jne  53f932                     ; Hanseatic city
53f92d  mov  byte [eax+edx+8], cl       ; writes past the event from the 17th town on
53f931  inc  edx
53f932  mov  edi, [0x6de4b0]            ; town count
53f938  inc  ecx
53f939  add  esi, 0x9f8
53f93f  cmp  ecx, edi
53f941  jb   53f91e
```

**Only eight entries are used.** The code from `0x53f943` shuffles the first eight bytes, and the loop at `0x53f9a8` fills the other eight with random numbers. The handler at `0x4e0334` reads eight towns as well (`0x4e03f2`: `cmp ecx, 8`).

**A savegame before and after.** These are two neighbours in the queue of the same game, with 32 towns, eight of them founded. The first line is the yearly event, the second the routine of merchant 24:

```text
              due         | next  | type  | data
27 July 1413  fd 80 df 07 | 68 01 | 1f 00 | ff ff ff ff ff ff 02 03 00 7b 63 00 02 79 82 64
              c9 70 df 07 | 03 00 | 04 00 | 18 00 00 83 48 f4 00 0d 02 19 5c 42 20 57 65 69

later         91 58 e0 07 | 9a 01 | 1f 00 | 00 0b 01 04 02 07 03 0c 1f 10 91 1f 9e 4e 3b 5b
              1c 1d 1e 1f | 50 00 | 04 00 | 18 00 00 83 48 f4 00 0d 03 03 5c 42 20 57 65 69
```

In August the yearly event was scheduled again for 1414. The indices 28 to 31 (`1c 1d 1e 1f`) of the last four towns ended up in the due time of the neighbour. By 8 September, 157 of the 654 events were overdue.

**Reproduced.** `0x53f8b0` was run in an x86 emulator on the memory of that game, with an event due in September 1413 in the next slot:

| Founded towns | Due time of the next event | Shift |
|---|---|---|
| 0 to 4 | `0x07dfa49a` | none |
| 5 | `0x07dfa41c` | half a day too early |
| 6 | `0x07df1d1c` | 136 days too early |
| 7 | `0x071e1d1c` | 136 years too early |
| 8 | `0x1f1e1d1c` | 4,174 years too late |

With the mod, the next event is unchanged in all nine cases, and the yearly event is the same as before, byte for byte.

## What changes

The loop stops after eight towns, the number the game uses. The patch has the same length as the original code, 41 bytes at `0x53f91a`. The listing is in `src/ffi.rs`.

The mod does not repair a savegame that is already damaged.

The release DLL was tested in the emulator. It has not been through a whole year in the running game yet.

The mod checks the patch site against the 1.1 executable and changes memory only.

## Installation

With the game closed, put `fix_event_queue_overflow.dll` in the modloader's `mods` directory. Remove the DLL to uninstall.

## Build and test

```powershell
cargo test --target=i686-pc-windows-msvc -p mod-fix-event-queue-overflow
cargo build --release -p mod-fix-event-queue-overflow
```

The DLL is in `target/i686-pc-windows-msvc/release/`.

use hooklet::windows::x86::replace_slice_rwx;
use log::{debug, error, warn};
use std::{arch::naked_asm, mem, slice};

// The town merchants' fishery routine sends the build command even if the lookup
// of the owner's office in the town (0x4df67e) returned null.
const AI_NO_OFFICE_JUMP: u32 = 0x4df68a;
const AI_NO_OFFICE_ORIGINAL: &[u8] = b"\x89\x45\xc4\x83\x7d\xc4\x00\x74\x32";
// Unreachable debug print: `mov edx, 1; test edx, edx; je +2; jmp +0x20` precedes it.
const AI_DEAD_CODE: u32 = 0x4df70b;
const AI_DEAD_CODE_ORIGINAL: &[u8] = b"\xba\x01\x00\x00\x00\x85\xd2\x74\x02\xeb\x20\x8b\x85";
const AI_NEXT_CANDIDATE: u32 = 0x4df741;

// The daily construction tick looks up the owner's office when a building is finished.
const TICK_OFFICE_CALL: u32 = 0x5200af;
const TICK_ORIGINAL: &[u8] = b"\x6a\x00\x52\x50\xb9\xa0\xe4\x6d\x00\xe8\xec\x07\x01\x00\x8b\xc8\x33\xc0\x8a\x46\x03";
const TICK_FREE_SLOT_ORIGINAL: &[u8] = b"\xc6\x06\xff\xc6\x46\x01\xff";
const TICK_NEXT_BUILDING_ORIGINAL: &[u8] = b"\x85\xdb\x0f\x87\xd4\xfa\xff\xff";
const TICK_FREE_SLOT: u32 = 0x520298;
const TICK_NEXT_BUILDING: u32 = 0x5204dc;

const GET_OFFICE: u32 = 0x5308a0;
const CLEAR_SITE: usize = 0x4facd0;
const VIEW_REMOVE_BUILDING: usize = 0x599040;
const FIND_BUILDING_EVENT: usize = 0x4dafe0;
const EVENTS: usize = 0x6dd73c;
const TOWN_VIEW_PTR: usize = 0x6e51ac;
const TOWN_VIEW_TOWN: usize = 0xc324;

const TOWN_INDEX: usize = 0x2c0;
const TOWN_BUILDINGS: usize = 0x75c;
const TOWN_CONSTRUCTION_HEAD: usize = 0x762;
const TOWN_MAP: usize = 0x7a4;

const NO_EVENT: u32 = 0xffff_ffff;

/// Businesses, houses and warehouses are linked into the owner's office when they are finished.
fn needs_office(building_type: u8) -> bool {
    (4..=30).contains(&building_type)
}

fn short_jump(opcode: u8, address: u32, target: u32) -> [u8; 2] {
    let displacement = target.wrapping_sub(address + 2) as i32;
    [opcode, i8::try_from(displacement).expect("target is in short jump range") as u8]
}

fn call(address: u32, target: u32) -> [u8; 5] {
    let mut bytes = [0xe8, 0, 0, 0, 0];
    bytes[1..].copy_from_slice(&target.wrapping_sub(address + 5).to_le_bytes());
    bytes
}

/// Replaces `get_office(merchant, town, create)` in the construction tick, where ESI is the
/// building and EDI the town. Without an office it returns to another place in the tick.
#[unsafe(naked)]
unsafe extern "C" fn tick_get_office() {
    naked_asm!(
        "push dword ptr [esp + 12]",
        "push dword ptr [esp + 12]",
        "push dword ptr [esp + 12]",
        "mov eax, {get_office}",
        "call eax",
        "test eax, eax",
        "jne 2f",
        "push esi",
        "push edi",
        "call {finish}",
        "test eax, eax",
        "je 2f",
        "mov dword ptr [esp], eax",
        "xor eax, eax",
        "2:",
        "ret 12",
        get_office = const GET_OFFICE,
        finish = sym finish_without_office,
    )
}

/// Returns the address at which the tick continues, or 0 for buildings that need no office.
unsafe extern "stdcall" fn finish_without_office(town: *mut u8, building: *mut u8) -> u32 {
    let [x, y, owner, building_type] = building.cast::<[u8; 4]>().read_unaligned();
    if !needs_office(building_type) {
        return 0;
    }
    let town_index = town.add(TOWN_INDEX).read();
    let slot = (building.offset_from(town.add(TOWN_BUILDINGS).cast::<*mut u8>().read_unaligned()) / 8) as u16;

    // The game refuses to demolish a building with a pending event. Try again on a later tick.
    let find_event: unsafe extern "thiscall" fn(usize, u32, u32, *mut u32, *mut u32) = mem::transmute(FIND_BUILDING_EVENT);
    let (mut event, mut event_end) = (NO_EVENT, NO_EVENT);
    find_event(EVENTS, town_index.into(), slot.into(), &mut event, &mut event_end);
    if event_end != NO_EVENT {
        let head = town.add(TOWN_CONSTRUCTION_HEAD).cast::<u16>();
        building.add(4).cast::<u16>().write_unaligned(head.read_unaligned());
        building.add(6).write(5);
        head.write_unaligned(slot);
        return TICK_NEXT_BUILDING;
    }

    warn!("Removing building type {building_type} at {x}/{y} in town {town_index}: merchant {owner} has no office there");
    // Same order as the demolition command at 0x53cf50.
    let view = (TOWN_VIEW_PTR as *const *mut u8).read();
    if !view.is_null() && view.add(TOWN_VIEW_TOWN).cast::<u32>().read_unaligned() == town_index.into() {
        let remove: unsafe extern "thiscall" fn(*mut u8, u32, u32) = mem::transmute(VIEW_REMOVE_BUILDING);
        remove(view, x.into(), y.into());
    }
    let clear: unsafe extern "thiscall" fn(*mut u8, u32, u32, u32, u32) = mem::transmute(CLEAR_SITE);
    clear(town.add(TOWN_MAP), x.into(), y.into(), building_type.into(), building.add(7).read().into());
    TICK_FREE_SLOT
}

unsafe fn matches(address: u32, expected: &[u8]) -> bool {
    slice::from_raw_parts(address as *const u8, expected.len()) == expected
}

#[no_mangle]
pub unsafe extern "C" fn start() -> u32 {
    let _ = log::set_logger(&win_dbg_logger::DEBUGGER_LOGGER);
    log::set_max_level(log::LevelFilter::Debug);

    if !matches(AI_NO_OFFICE_JUMP - 7, AI_NO_OFFICE_ORIGINAL)
        || !matches(AI_DEAD_CODE - 11, AI_DEAD_CODE_ORIGINAL)
        || !matches(TICK_OFFICE_CALL - 9, TICK_ORIGINAL)
        || !matches(TICK_FREE_SLOT, TICK_FREE_SLOT_ORIGINAL)
        || !matches(TICK_NEXT_BUILDING, TICK_NEXT_BUILDING_ORIGINAL)
    {
        error!("Unsupported executable");
        return 1;
    }

    // The jump target must be in place before the jump that uses it.
    let patched = replace_slice_rwx(TICK_OFFICE_CALL, &call(TICK_OFFICE_CALL, tick_get_office as *const () as u32))
        .and_then(|_| replace_slice_rwx(AI_DEAD_CODE, &short_jump(0xeb, AI_DEAD_CODE, AI_NEXT_CANDIDATE)))
        .and_then(|_| replace_slice_rwx(AI_NO_OFFICE_JUMP, &short_jump(0x74, AI_NO_OFFICE_JUMP, AI_DEAD_CODE)));
    if let Err(e) = patched {
        error!("Failed to deploy patch: {e:?}");
        return 1;
    }
    debug!("Settlement fishery crash fix installed");
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_office_buildings_are_removed() {
        // Types the tick at 0x5200c5 links into office +0x2ce or +0x2d0.
        assert!(needs_office(5));
        assert!(needs_office(4) && needs_office(30));
        // Town facilities, roads and walls are finished without an office.
        assert!([1, 2, 3, 31, 0x28, 0x32, 0x33, 0x36, 0xff].into_iter().all(|t| !needs_office(t)));
    }

    #[test]
    fn ai_jumps_reach_the_next_candidate() {
        assert_eq!(short_jump(0x74, AI_NO_OFFICE_JUMP, AI_DEAD_CODE), [0x74, 0x7f]);
        assert_eq!(short_jump(0xeb, AI_DEAD_CODE, AI_NEXT_CANDIDATE), [0xeb, 0x34]);
    }

    #[test]
    fn call_encodes_the_original_target() {
        assert_eq!(call(TICK_OFFICE_CALL, GET_OFFICE), TICK_ORIGINAL[9..14]);
    }
}

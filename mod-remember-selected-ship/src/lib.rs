use hooklet::windows::x86::{hook_call_rel32, hook_function_pointer, CallRel32Hook, FunctionPointerHook};
use p3_api::{data::p3_ptr::P3Pointer, ships::ShipsPtr};
use std::{
    mem, slice,
    sync::{
        atomic::{AtomicU16, Ordering},
        Mutex,
    },
};
use windows::Win32::System::{
    LibraryLoader::GetModuleHandleA,
    ProcessStatus::{GetModuleInformation, MODULEINFO},
    Threading::GetCurrentProcess,
};

const SHIPS: ShipsPtr = ShipsPtr::new();
const NO_SHIP: u16 = 0xffff;
const BASE: u32 = 0x400000;

const SHIP_PANEL: *const u32 = 0x6ce6d0 as _;
const SHIP_PANEL_CLOSED: u32 = 0x488540;
const SHIP_PANEL_CLOSED_SLOT: u32 = 0x66f480;
const GET_SELECTED_SHIPS: u32 = 0x4885a0;
const LIST_SHIPS_IN_TOWN: u32 = 0x504ac0;

/// Calls that build a menu's ship list right before the menu picks the first entry.
const MENU_CALLS: [u32; 9] = [
    0x5f48dd, // Shipyard: repair
    0x5f4c2b, // Shipyard: upgrade
    0x5f4d56, // Shipyard: rename
    0x5cf1f5, // Tavern: sailors
    0x5cf162, // Tavern: captain
    0x5cf418, // Tavern: weapons dealer
    0x5cf27a, // Tavern: pirate
    0x5cf551, // Tavern: passengers and escorts
    0x5c13a4, // Weaponsmith
];

static LAST_SELECTED: AtomicU16 = AtomicU16::new(NO_SHIP);
static HOOKS: Mutex<Option<(FunctionPointerHook, Vec<CallRel32Hook>)>> = Mutex::new(None);

/// Keeps the last known ship if nothing is selected right now.
unsafe fn remember_selection() {
    let panel = *SHIP_PANEL;
    if panel == 0 {
        return;
    }
    let get_selected: unsafe extern "thiscall" fn(u32, *mut *const u16, *mut u8, u32) -> i32 = mem::transmute(GET_SELECTED_SHIPS);
    let mut ships: *const u16 = std::ptr::null();
    if get_selected(panel, &mut ships, std::ptr::null_mut(), 0) > 0 && !ships.is_null() {
        LAST_SELECTED.store(*ships, Ordering::Relaxed);
    }
}

fn move_to_front(ships: &mut [u16], ship: u16) -> bool {
    let Some(position) = ships.iter().position(|&s| s == ship) else {
        return false;
    };
    ships[..=position].rotate_right(1);
    true
}

/// Some menus list a convoy by its flagship only.
fn flagship(ship: u16) -> Option<u16> {
    let convoy = SHIPS.get_convoy(SHIPS.get_ship(ship)?.get_convoy_id())?;
    Some(unsafe { convoy.get(0x10) })
}

unsafe extern "thiscall" fn list_ships_in_town(ships: u32, merchant: u32, town: u32, filter: u32, extra: u32) -> *mut u16 {
    let original: unsafe extern "thiscall" fn(u32, u32, u32, u32, u32) -> *mut u16 = mem::transmute(LIST_SHIPS_IN_TOWN);
    let list = original(ships, merchant, town, filter, extra);
    if list.is_null() {
        return list;
    }
    remember_selection();
    let ship = LAST_SELECTED.load(Ordering::Relaxed);
    if ship != NO_SHIP {
        // The list starts with its length.
        let entries = slice::from_raw_parts_mut(list.add(1), (*list).into());
        if !move_to_front(entries, ship) {
            if let Some(flagship) = flagship(ship) {
                move_to_front(entries, flagship);
            }
        }
    }
    list
}

/// The game drops the selection when another panel replaces the ship panel.
unsafe extern "thiscall" fn ship_panel_closed(panel: u32) {
    remember_selection();
    let original: unsafe extern "thiscall" fn(u32) = mem::transmute(SHIP_PANEL_CLOSED);
    original(panel);
}

unsafe fn is_supported() -> bool {
    let Ok(module) = GetModuleHandleA(None) else { return false };
    let mut info = MODULEINFO::default();
    if !GetModuleInformation(GetCurrentProcess(), module, &mut info, mem::size_of::<MODULEINFO>() as u32).as_bool()
        || info.lpBaseOfDll as usize != BASE as usize
        || info.SizeOfImage < 0x2e51b0
    {
        return false;
    }
    let code: [(u32, &[u8]); 3] = [
        (LIST_SHIPS_IN_TOWN, b"\x8b\x44\x24\x04\x83\xec\x08\x55"),
        (GET_SELECTED_SHIPS, b"\x8b\x44\x24\x08\x85\xc0\x74\x08"),
        (SHIP_PANEL_CLOSED, b"\x56\x8b\xf1\x83\xc8\xff\x89\x86"),
    ];
    code.iter()
        .all(|&(address, bytes)| slice::from_raw_parts(address as *const u8, bytes.len()) == bytes)
        && *(SHIP_PANEL_CLOSED_SLOT as *const u32) == SHIP_PANEL_CLOSED
        && MENU_CALLS
            .iter()
            .all(|&site| *(site as *const u8) == 0xe8 && (site + 5).wrapping_add(((site + 1) as *const u32).read_unaligned()) == LIST_SHIPS_IN_TOWN)
}

#[no_mangle]
extern "C" fn start() -> u32 {
    unsafe {
        if !is_supported() {
            return 1;
        }
        let Ok(panel_hook) = hook_function_pointer(SHIP_PANEL_CLOSED_SLOT - BASE, ship_panel_closed as *const () as u32) else {
            return 2;
        };
        let mut menu_hooks = Vec::new();
        for site in MENU_CALLS {
            let Ok(hook) = hook_call_rel32(site - BASE, list_ships_in_town as *const () as u32) else {
                return 3;
            };
            menu_hooks.push(hook);
        }
        *HOOKS.lock().unwrap() = Some((panel_hook, menu_hooks));
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_ship_comes_first_and_the_rest_keeps_its_order() {
        let mut ships = [576, 540, 521, 522];
        assert!(move_to_front(&mut ships, 521));
        assert_eq!(ships, [521, 576, 540, 522]);
    }

    #[test]
    fn repeated_calls_do_not_shuffle_the_list() {
        let mut ships = [521, 576, 540];
        assert!(move_to_front(&mut ships, 521));
        assert_eq!(ships, [521, 576, 540]);
    }

    #[test]
    fn unavailable_ship_leaves_the_list_alone() {
        let mut ships = [576, 540];
        assert!(!move_to_front(&mut ships, 521));
        assert_eq!(ships, [576, 540]);
        assert!(!move_to_front(&mut [], 521));
    }
}

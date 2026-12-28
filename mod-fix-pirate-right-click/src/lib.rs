use hooklet::windows::x86::{hook_call_rel32, CallRel32Hook};
use p3_api::{
    data::p3_ptr::P3Pointer,
    ship::ShipPtr,
    ships::{ShipsPtr, SHIPS_ADDRESS},
};
use std::{mem, ptr, slice, sync::Mutex};
use windows::Win32::System::{
    LibraryLoader::GetModuleHandleA,
    ProcessStatus::{GetModuleInformation, MODULEINFO},
    Threading::GetCurrentProcess,
};

const SHIPS: ShipsPtr = ShipsPtr::new();
const NO_SHIP: u16 = 0xffff;
const BASE: u32 = 0x400000;

const PLAYER_MERCHANT: *const u32 = 0x6dfc14 as _;
const SHIP_PANEL: *const u32 = 0x6ce6d0 as _;
const GET_SELECTED_SHIPS: u32 = 0x4885a0;
const CLICK_ON_SHIPS: u32 = 0x44fb40;
const RIGHT_CLICK_CALL: u32 = 0x449b08;
const RIGHT_BUTTON: i32 = -3;

// Sea map view
const DRAWN_SHIPS: u32 = 0x28a4;
const DRAWN_SHIPS_LEN: u32 = 0x2908;

// Ship list
const MAX_CHASE_DISTANCE_SQUARED: *const u16 = (SHIPS_ADDRESS + 0xfc) as _;

// Ship
const OWNER: u32 = 0x00;
const PREVIOUS_BY_X: u32 = 0x0a;
const NEXT_BY_X: u32 = 0x0c;
const SIGHT_SLOTS: u32 = 0x50;
const PIRATE_FLAG: u32 = 0x15c;

const AT_SEA: u16 = 0x0f;
const AT_SEA_ALTERNATIVE: u16 = 0x10;
const PIRATE: u16 = 0x12;

static HOOK: Mutex<Option<CallRel32Hook>> = Mutex::new(None);

type ClickOnShips = unsafe extern "thiscall" fn(u32, i32, i32, i32, u32) -> u8;

/// Puts another value in place and restores the old one when dropped.
struct Replaced<T: Copy> {
    address: *mut T,
    old: T,
}

impl<T: Copy> Replaced<T> {
    unsafe fn new(address: *mut T, value: T) -> Self {
        let old = address.read_unaligned();
        address.write_unaligned(value);
        Self { address, old }
    }
}

impl<T: Copy> Drop for Replaced<T> {
    fn drop(&mut self) {
        unsafe { self.address.write_unaligned(self.old) }
    }
}

/// The convoy's flagship, or the ship itself if it sails alone.
fn commander(id: u16) -> Option<u16> {
    let ship = SHIPS.get_ship(id)?;
    Some(match SHIPS.get_convoy(ship.get_convoy_id()) {
        Some(convoy) => unsafe { convoy.get(0x10) },
        None => id,
    })
}

/// The same conditions under which the game accepts the order and keeps up the chase.
/// Anything else has to stay a waypoint, because the game would drop the order silently.
unsafe fn can_chase(ship: ShipPtr, target: ShipPtr, player: u32, ships: u16, max_distance_squared: u16) -> bool {
    let owner = |ship: &ShipPtr| ship.get::<u8>(OWNER) as u32;
    if owner(&ship) != player || owner(&target) == player || !matches!(ship.get_status(), AT_SEA | AT_SEA_ALTERNATIVE) {
        return false;
    }
    let is_pirate = match target.get_status() {
        // Pirates in their hideout are not part of the list of ships at sea.
        PIRATE => target.get::<u16>(PREVIOUS_BY_X) < ships || target.get::<u16>(NEXT_BY_X) < ships,
        AT_SEA => target.get::<u8>(PIRATE_FLAG) != 0,
        _ => false,
    };
    let dx = (target.get_x() >> 16) - (ship.get_x() >> 16);
    let dy = (target.get_y() >> 16) - (ship.get_y() >> 16);
    is_pirate && dx * dx + dy * dy <= max_distance_squared as i32
}

/// All drawn pirates the ship can chase, topmost first.
unsafe fn drawn_pirates(view: u32, ship: ShipPtr) -> Vec<u16> {
    let drawn = *((view + DRAWN_SHIPS) as *const *const u32);
    let len = *((view + DRAWN_SHIPS_LEN) as *const i32);
    if drawn.is_null() || len <= 0 {
        return Vec::new();
    }
    let (player, ships, max_distance_squared) = (*PLAYER_MERCHANT, SHIPS.get_ships_size(), *MAX_CHASE_DISTANCE_SQUARED);
    slice::from_raw_parts(drawn, len as usize)
        .iter()
        .rev()
        .filter_map(|&id| u16::try_from(id).ok())
        .filter(|&id| commander(id) == Some(id))
        .filter(|&id| {
            SHIPS
                .get_ship(id)
                .is_some_and(|target| can_chase(ship, target, player, ships, max_distance_squared))
        })
        .collect()
}

/// The game only looks for a target in the two sight slots of the selected ship. If it finds none, offer it the drawn
/// pirates in these slots one after the other. Its own code still tests the pixel under the cursor and gives the order.
unsafe extern "thiscall" fn click_on_ships(view: u32, x: i32, y: i32, button: i32, flag: u32) -> u8 {
    let original: ClickOnShips = mem::transmute(CLICK_ON_SHIPS);
    let hit = original(view, x, y, button, flag);
    let panel = *SHIP_PANEL;
    if hit != 0 || button != RIGHT_BUTTON || panel == 0 {
        return hit;
    }

    let get_selected: unsafe extern "thiscall" fn(u32, *mut *mut u16, *mut u8, u32) -> i32 = mem::transmute(GET_SELECTED_SHIPS);
    let mut selected: *mut u16 = ptr::null_mut();
    if get_selected(panel, &mut selected, ptr::null_mut(), 0) != 1 || selected.is_null() {
        return hit;
    }
    let Some(id) = commander(*selected) else { return hit };
    let Some(ship) = SHIPS.get_ship(id) else { return hit };
    let pirates = drawn_pirates(view, ship);
    if pirates.is_empty() {
        return hit;
    }

    let _selected = Replaced::new(selected, id);
    let slots = (ship.address + SIGHT_SLOTS) as *mut [u16; 2];
    for pirate in pirates {
        let _slots = Replaced::new(slots, [pirate, NO_SHIP]);
        if original(view, x, y, button, flag) != 0 {
            return 1;
        }
    }
    hit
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
    let code: [(u32, &[u8]); 4] = [
        (CLICK_ON_SHIPS, b"\x81\xec\xa8\x00\x00\x00\xa1\x94\xd8\x6d\x00"),
        (0x44fba5, b"\x83\xfd\x01\x0f\x85\xa9\x14\x00\x00"), // exactly one ship selected
        (0x44fbe1, b"\x66\x8b\x70\x50\x66\x8b\x40\x52"),     // reads both sight slots
        (GET_SELECTED_SHIPS, b"\x8b\x44\x24\x08\x85\xc0\x74\x08"),
    ];
    code.iter()
        .all(|&(address, bytes)| slice::from_raw_parts(address as *const u8, bytes.len()) == bytes)
        && *(RIGHT_CLICK_CALL as *const u8) == 0xe8
        && (RIGHT_CLICK_CALL + 5).wrapping_add(((RIGHT_CLICK_CALL + 1) as *const u32).read_unaligned()) == CLICK_ON_SHIPS
}

#[no_mangle]
extern "C" fn start() -> u32 {
    unsafe {
        if !is_supported() {
            return 1;
        }
        let Ok(hook) = hook_call_rel32(RIGHT_CLICK_CALL - BASE, click_on_ships as *const () as u32) else {
            return 2;
        };
        *HOOK.lock().unwrap() = Some(hook);
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use p3_api::ship::SHIP_SIZE;

    const PLAYER: u8 = 36;
    const SHIPS_LEN: u16 = 640;
    const RANGE: u16 = 110 * 110;

    struct Memory([u8; SHIP_SIZE as usize]);

    impl Memory {
        fn new(owner: u8, status: u16, x: i32, y: i32) -> Self {
            let mut memory = Self([0; SHIP_SIZE as usize]);
            memory.set(OWNER, &[owner]);
            memory.set(PREVIOUS_BY_X, &12u16.to_le_bytes());
            memory.set(NEXT_BY_X, &NO_SHIP.to_le_bytes());
            memory.set(0x1c, &(x << 16).to_le_bytes());
            memory.set(0x20, &(y << 16).to_le_bytes());
            memory.set(0x134, &status.to_le_bytes());
            memory
        }

        fn set(&mut self, offset: u32, bytes: &[u8]) {
            self.0[offset as usize..][..bytes.len()].copy_from_slice(bytes);
        }

        fn chases(&self, target: &Self) -> bool {
            let ship = |memory: &Self| ShipPtr::new(memory.0.as_ptr() as u32);
            unsafe { can_chase(ship(self), ship(target), PLAYER as u32, SHIPS_LEN, RANGE) }
        }
    }

    #[test]
    fn chases_pirates_on_every_side() {
        let ship = Memory::new(PLAYER, AT_SEA, 924, 726);
        for (x, y) in [(860, 726), (988, 726), (924, 662), (924, 790)] {
            assert!(ship.chases(&Memory::new(40, PIRATE, x, y)));
        }
    }

    #[test]
    fn range_ends_where_the_game_drops_the_order() {
        let ship = Memory::new(PLAYER, AT_SEA, 500, 500);
        assert!(ship.chases(&Memory::new(40, PIRATE, 610, 500)));
        assert!(!ship.chases(&Memory::new(40, PIRATE, 611, 500)));
        assert!(!ship.chases(&Memory::new(40, PIRATE, 32767, 32767)));
    }

    #[test]
    fn leaves_merchants_and_own_ships_alone() {
        let ship = Memory::new(PLAYER, AT_SEA, 500, 500);
        let mut other = Memory::new(5, AT_SEA, 510, 500);
        assert!(!ship.chases(&other));
        other.set(PIRATE_FLAG, &[1]);
        assert!(ship.chases(&other));
        other.set(OWNER, &[PLAYER]);
        assert!(!ship.chases(&other));
    }

    #[test]
    fn needs_both_ships_at_sea() {
        let mut pirate = Memory::new(40, PIRATE, 510, 500);
        assert!(!Memory::new(PLAYER, 0, 500, 500).chases(&pirate));
        pirate.set(PREVIOUS_BY_X, &NO_SHIP.to_le_bytes());
        assert!(!Memory::new(PLAYER, AT_SEA, 500, 500).chases(&pirate));
    }

    #[test]
    fn replaced_values_come_back() {
        let mut slots = [94u16, 579];
        let address = &mut slots as *mut [u16; 2];
        unsafe {
            let replaced = Replaced::new(address, [7, NO_SHIP]);
            assert_eq!(address.read(), [7, NO_SHIP]);
            drop(replaced);
            assert_eq!(address.read(), [94, 579]);
        }
    }
}

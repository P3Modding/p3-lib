use hooklet::windows::x86::{hook_call_rel32, CallRel32Hook};
use p3_api::{
    data::{class27::Class27Ptr, enums::WareId, p3_ptr::P3Pointer},
    game_world::GAME_WORLD_PTR as WORLD,
    operation::Operation,
    operations::{execute_operation, OPERATIONS_PTR as OPS},
    ship::ShipPtr,
    ships::ShipsPtr,
    town::get_town_name,
};
use std::{mem, sync::Mutex};
use strum::IntoEnumIterator;
use windows::Win32::{
    System::{
        LibraryLoader::GetModuleHandleA,
        ProcessStatus::{GetModuleInformation, MODULEINFO},
        Threading::GetCurrentProcess,
    },
    UI::Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT},
};

const SHIPS: ShipsPtr = ShipsPtr::new();
const PUSH: u32 = 0x543f10;
const CLEAR: u32 = 0x544040;
const SHUTDOWN: u32 = 0x54a860;
const EXECUTE: u32 = 0x535760;
type Command = [u32; 5];

struct Trip {
    ship: u16,
    convoy: Option<u16>,
    owner: u8,
    target: u8,
    back: Command,
    queued: bool,
}

static TRIPS: Mutex<Vec<Trip>> = Mutex::new(Vec::new());
static HOOKS: Mutex<Vec<CallRel32Hook>> = Mutex::new(Vec::new());

fn return_order(id: u16, port: Option<u8>, x: i32, y: i32) -> Command {
    // Ship positions are 16.16 fixed point. The move command takes map coordinates.
    match port {
        Some(town) => [0, id.into(), town.into(), 0, 0],
        None => [0, id.into(), 0xff, (x >> 16) as u32, (y >> 16) as u32],
    }
}

fn convoy_id(ship: &ShipPtr) -> Option<u16> {
    let id = ship.get_convoy_id();
    (id < SHIPS.get_convoys_size()).then_some(id)
}

unsafe fn can_command(ship: &ShipPtr, id: u16, owner: u8) -> bool {
    // A move order for a non-flagship detaches it from the convoy.
    ship.get::<u8>(0) == owner && SHIPS.get_convoy(ship.get_convoy_id()).is_none_or(|c| c.get::<u16>(0x10) == id)
}

unsafe extern "thiscall" fn push(queue: u32, op: *const u32) {
    let original: unsafe extern "thiscall" fn(u32, *const u32) = mem::transmute(PUSH);
    if *op == 0 && OPS.get_status() & 12 == 0 {
        let id = *op.add(1);
        let town = *op.add(2);
        if let Ok(id) = u16::try_from(id) {
            let mut trips = TRIPS.lock().unwrap();
            trips.retain(|t| t.ship != id);
            if town < u32::from(WORLD.get_towns_count()) && GetKeyState(VK_SHIFT.0.into()) < 0 {
                let Some(trip) = Trip::begin(id, town as u8) else { return };
                trips.push(trip);
            }
        }
    }
    original(queue, op);
}

const TICKER: u32 = 0x42bb20;
const ASSIGN_STRING: u32 = 0x64f313;

unsafe fn ticker(text: &str) {
    let ui = Class27Ptr::new();
    if ui.address == 0 || *(0x6e51ac as *const u32) == 0 {
        return;
    }
    let bytes: Vec<u8> = text.chars().map(|ch| u8::try_from(ch).unwrap_or(b'?')).collect();
    // The ticker takes an MFC CString by value and releases it on return.
    let mut string = *(0x6c7ccc as *const u32);
    let assign: unsafe extern "thiscall" fn(&mut u32, usize, *const u8) = mem::transmute(ASSIGN_STRING);
    let show: unsafe extern "thiscall" fn(u32, u32) = mem::transmute(TICKER);
    assign(&mut string, bytes.len(), bytes.as_ptr());
    show(ui.address, string);
}

unsafe fn has_office(target: u8, owner: u8) -> bool {
    if WORLD.get_office_index(target, owner.into()).is_some() {
        return true;
    }
    if let Some(town) = get_town_name(target) {
        ticker(&format!("You have no trading office in {town}."));
    }
    false
}

impl Trip {
    unsafe fn begin(id: u16, target: u8) -> Option<Self> {
        let ship = SHIPS.get_ship(id)?;
        let owner = u8::try_from(OPS.get_player_merchant_index()).ok()?;
        let convoy = convoy_id(&ship);
        if !can_command(&ship, id, owner) || !has_office(target, owner) {
            return None;
        }
        let port = match ship.get_status() {
            0..=3 => Some(ship.get_last_town_index()?),
            15 | 16 => None,
            _ => return None,
        };
        Some(Self {
            ship: id,
            convoy,
            owner,
            target,
            back: return_order(id, port, ship.get_x(), ship.get_y()),
            queued: true,
        })
    }

    unsafe fn cargo(&self, ship: &ShipPtr) -> Option<[i32; 24]> {
        let Some(id) = self.convoy else { return Some(ship.get_wares()) };
        let mut next = SHIPS.get_convoy(id)?.get::<u16>(0x0a);
        let mut total = [0i32; 24];
        let mut remaining = SHIPS.get_ships_size();
        while let Some(member) = SHIPS.get_ship(next) {
            remaining = remaining.checked_sub(1)?;
            if member.get_convoy_id() != id {
                return None;
            }
            if member.get::<u8>(0) == self.owner {
                for (sum, amount) in total.iter_mut().zip(member.get_wares()) {
                    *sum = sum.checked_add(amount)?;
                }
            }
            next = member.get_next_ship_in_convoy();
        }
        Some(total)
    }

    unsafe fn advance(&mut self) -> bool {
        // The current batch has been copied but has not executed yet.
        if mem::take(&mut self.queued) {
            return true;
        }
        let Some(ship) = SHIPS.get_ship(self.ship) else { return false };
        if self.convoy != convoy_id(&ship) || !can_command(&ship, self.ship, self.owner) || OPS.get_player_merchant_index() != i32::from(self.owner) {
            return false;
        }
        let at_target = ship.get_last_town_index() == Some(self.target);
        if ship.get_status() >= 4 || !at_target {
            return ship.get_destination_town_index() == self.target;
        }
        if ship.get_status() == 2 || u16::from(self.target) >= WORLD.get_towns_count() || !has_office(self.target, self.owner) {
            return false;
        }
        let Some(cargo) = self.cargo(&ship) else { return false };
        let merchant_index = self.owner.into();
        for (ware_id, amount) in WareId::iter().zip(cargo) {
            if amount <= 0 {
                continue;
            }
            let op = match self.convoy {
                Some(convoy_index) => Operation::MoveWaresConvoy {
                    raw_amount: amount,
                    convoy_index,
                    ware: ware_id,
                    merchant_index,
                    to_ship: false,
                },
                None => Operation::ShipMoveWares {
                    amount,
                    ship_index: self.ship,
                    ware_id,
                    merchant_index,
                    to_ship: false,
                },
            };
            execute_operation(&op);
        }
        let empty = self.cargo(&ship) == Some([0; 24]);
        if let Some(town) = get_town_name(self.target) {
            let name = ship.get_name();
            let prefix = if self.convoy.is_some() { "Convoy " } else { "" };
            let message = if !empty {
                format!("{prefix}{name} could not unload all cargo in {town}.")
            } else if cargo == [0; 24] {
                format!("{prefix}{name} arrived in {town} without cargo.")
            } else {
                format!("{prefix}{name} unloaded all cargo in {town}.")
            };
            ticker(&message);
        }
        if empty && self.back[2] != u32::from(self.target) {
            let execute: unsafe extern "thiscall" fn(&Command) = mem::transmute(EXECUTE);
            execute(&self.back);
        }
        false
    }
}

unsafe extern "thiscall" fn next_batch(queue: u32) {
    let clear: unsafe extern "thiscall" fn(u32) = mem::transmute(CLEAR);
    clear(queue);
    TRIPS.lock().unwrap().retain_mut(|trip| trip.advance());
}

unsafe extern "thiscall" fn shutdown(ops: u32) {
    TRIPS.lock().unwrap().clear();
    let original: unsafe extern "thiscall" fn(u32) = mem::transmute(SHUTDOWN);
    original(ops);
}

#[no_mangle]
extern "C" fn start() -> u32 {
    unsafe {
        let Ok(module) = GetModuleHandleA(None) else { return 1 };
        let mut info = MODULEINFO::default();
        if !GetModuleInformation(GetCurrentProcess(), module, &mut info, mem::size_of::<MODULEINFO>() as u32).as_bool()
            || info.lpBaseOfDll as usize != 0x400000
            || info.SizeOfImage < 0x2e51b0
        {
            return 1;
        }
        if std::slice::from_raw_parts(TICKER as *const u8, 7) != b"\x6a\xff\x68\xc1\xd1\x65\x00"
            || std::slice::from_raw_parts(ASSIGN_STRING as *const u8, 8) != b"\x56\x57\x8b\x7c\x24\x0c\x8b\xf1"
        {
            return 1;
        }
        let calls = [
            (0x54aabd, PUSH, push as *const ()),
            (0x5468e9, CLEAR, next_batch as *const ()),
            (0x54a9d0, SHUTDOWN, shutdown as *const ()),
        ];
        for (site, dest, _) in calls {
            if *(site as *const u8) != 0xe8 || (site + 5u32).wrapping_add(((site + 1) as *const u32).read_unaligned()) != dest {
                return 1;
            }
        }
        let mut hooks = Vec::new();
        for (site, _, replacement) in calls {
            let Ok(hook) = hook_call_rel32(site - 0x400000, replacement as u32) else {
                return 2;
            };
            hooks.push(hook);
        }
        *HOOKS.lock().unwrap() = hooks;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_return_matches_native_town_order() {
        let expected = Operation::MoveShipToTown {
            ship_index: 112,
            town_index: 9,
        }
        .to_raw();
        assert_eq!(return_order(112, Some(9), 975 << 16, 1312 << 16).map(u32::to_le_bytes).concat(), expected);
    }

    #[test]
    fn sea_return_uses_whole_map_coordinates() {
        let order = return_order(121, None, 0x03e9_ffff, 0x0511_8000);
        assert_eq!(order, [0, 121, 255, 1001, 1297]);
    }
}

use hooklet::windows::x86::{get_rel32_from_absolute, replace_slice_rwx};
use log::{debug, error};
use p3_api::{
    data::p3_ptr::P3Pointer,
    game_world::{GAME_WORLD_ADDRESS, GAME_WORLD_PTR},
    ship::ShipPtr,
    ships::ShipsPtr,
};
use std::{mem, slice};

use crate::rules::{best_town, days_at_sea, rating, value_of_load, Offer};

/// `call 0x518ff0` in the harbour routine `0x518b80`, the only call: a ship of the AI lies in its
/// base and needs a town to trade with.
const CHOOSE_TARGET_CALL: u32 = 0x518c98;
const CHOOSE_TARGET: u32 = 0x518ff0;

/// `tradable(from, to, ware, days, &margin)`: how much of a ware can be moved with a profit.
const TRADABLE: u32 = 0x52f030;
/// `this` of [`TRADABLE`].
const PRICES: u32 = 0x6de3d8;
/// `days(town)` of a ship, always 1 in practice. Only used to ask the same question as the game.
const DAYS_OF_THE_GAME: u32 = 0x516ab0;
/// `distance(town, town)` of the game world, in days.
const DISTANCE: u32 = 0x531b70;

/// Tables with one entry per ware.
const BASE_PRICES: *const f32 = 0x673a18 as *const f32;
const WEIGHTS: *const u8 = 0x673684 as *const u8;
const SOLD_IN_BARRELS: *const u8 = 0x672c14 as *const u8;
/// One entry per ship type.
const SPEEDS: *const u16 = 0x67366c as *const u16;

/// Wares in the markets. The four weapons behind them are not traded there.
const WARES: u32 = 20;
/// Smaller amounts do not count: 3 loads or 5 barrels (`0x519078`).
const MIN_LOADS: i32 = 6000;
const MIN_BARRELS: i32 = 1000;

const MERCHANT_COUNT: u32 = 0x0a;
const MERCHANT_FIRST_SHIP: u32 = 0x0e;
/// 0 is the player, 1 a competitor. Town traders have [`TYPE_TOWN_TRADER`] set.
const MERCHANT_TYPE: u32 = 0x08;
const TYPE_PLAYER: u16 = 0;
const TYPE_TOWN_TRADER: u16 = 4;

const TOWN_FLAGS: u32 = 0x2c8;
/// Towns the AI does not sail to (`0x518d84`).
const TOWN_CLOSED: u32 = 0x4000e00;
/// On a river, out of reach for Kogge and Holk.
const TOWN_RIVER: u32 = 1;
const TOWN_BUILDINGS: u32 = 0x76c;
const TOWN_MARKET_OPEN: u32 = 0x100;

const SHIP_OWNER: u32 = 0x00;
const SHIP_TYPE: u32 = 0x0e;
const SHIP_CAPACITY: u32 = 0x10;
const SHIP_DESTINATION: u32 = 0x38;
const SHIP_TOWN: u32 = 0x39;
const SHIP_WEAPONS: u32 = 0x11c;
const SHIP_STATUS: u32 = 0x134;
const STATUS_UNDER_CONSTRUCTION: u16 = 14;
const SHIP_BASE: u32 = 0x13a;
const SHIP_TARGET: u32 = 0x13b;
const TYPE_KOGGE_OR_HOLK: u8 = 2;

fn is_competitor(merchant_type: u16) -> bool {
    merchant_type != TYPE_PLAYER && merchant_type & TYPE_TOWN_TRADER == 0
}

unsafe fn belongs_to_competitor(ship: &ShipPtr) -> bool {
    let owner: u8 = ship.get(SHIP_OWNER);
    u16::from(owner) < GAME_WORLD_PTR.get(MERCHANT_COUNT) && is_competitor(GAME_WORLD_PTR.get_merchant(owner.into()).get(MERCHANT_TYPE))
}

/// Number of the other competitors' ships that trade with each town at the moment.
unsafe fn ships_per_town(own: &ShipPtr, towns: u8) -> Vec<u32> {
    let ships = ShipsPtr::new();
    let mut count = vec![0; towns.into()];
    for merchant in 0..GAME_WORLD_PTR.get(MERCHANT_COUNT) {
        let merchant = GAME_WORLD_PTR.get_merchant(merchant);
        if !is_competitor(merchant.get(MERCHANT_TYPE)) {
            continue;
        }
        let first = ships.get_ship(merchant.get(MERCHANT_FIRST_SHIP));
        let fleet = std::iter::successors(first, |ship| ships.get_ship(ship.get_next_ship_index_of_merchant()));
        for ship in fleet.take(ships.get_ships_size().into()) {
            let (base, target): (u8, u8) = (ship.get(SHIP_BASE), ship.get(SHIP_TARGET));
            let in_service = ship.get::<u16>(SHIP_STATUS) != STATUS_UNDER_CONSTRUCTION;
            if in_service && target != base && ship.address != own.address {
                if let Some(count) = count.get_mut(usize::from(target)) {
                    *count += 1;
                }
            }
        }
    }
    count
}

/// Can the ship trade there? The game has a mask with one bit per town for this, which has no bits
/// left from the 33rd town on.
unsafe fn is_open(town: u8, ship_type: u8) -> bool {
    let town = GAME_WORLD_PTR.get_town(town);
    let river = if ship_type & TYPE_KOGGE_OR_HOLK != 0 { TOWN_RIVER } else { 0 };
    town.get::<u32>(TOWN_FLAGS) & (TOWN_CLOSED | river) == 0 && town.get::<u32>(TOWN_BUILDINGS) & TOWN_MARKET_OPEN != 0
}

/// The wares the game would take from one town to the other.
unsafe fn offers(from: u8, to: u8, days: u32) -> Vec<Offer> {
    let tradable: unsafe extern "thiscall" fn(u32, u32, u32, u32, u32, *mut f32) -> i32 = mem::transmute(TRADABLE);
    (0..WARES)
        .filter_map(|ware| {
            let index = ware as usize;
            let mut margin = 0.0;
            let amount = tradable(PRICES, from.into(), to.into(), ware, days, &mut margin);
            let minimum = if *SOLD_IN_BARRELS.add(index) == 0 { MIN_LOADS } else { MIN_BARRELS };
            (amount >= minimum).then(|| Offer {
                amount,
                margin,
                base_price: *BASE_PRICES.add(index),
                weight: f32::from(*WEIGHTS.add(index)),
            })
        })
        .collect()
}

unsafe fn best_target(ship: &ShipPtr) -> Option<u8> {
    let days_of_the_game: unsafe extern "thiscall" fn(u32, u32) -> u32 = mem::transmute(DAYS_OF_THE_GAME);
    let distance: unsafe extern "thiscall" fn(u32, u32, u32) -> u8 = mem::transmute(DISTANCE);

    let towns = GAME_WORLD_PTR.get_towns_count() as u8;
    let (base, ship_type): (u8, u8) = (ship.get(SHIP_BASE), ship.get(SHIP_TYPE));
    if base >= towns {
        return None;
    }
    let hold = ship.get::<i32>(SHIP_CAPACITY) - ship.get::<i32>(SHIP_WEAPONS);
    let speed = *SPEEDS.add((ship_type & 3).into());
    let others = ships_per_town(ship, towns);

    best_town((0..towns).filter(|&town| town != base && is_open(town, ship_type)).map(|town| {
        let days = days_of_the_game(ship.address, town.into());
        let value = value_of_load(offers(base, town, days), hold) + value_of_load(offers(town, base, days), hold);
        let days = days_at_sea(distance(GAME_WORLD_ADDRESS, base.into(), town.into()), speed);
        (town, rating(value, days, others[usize::from(town)]))
    }))
}

/// Replaces `0x518ff0` for the competitors. Town traders keep the choice of the game.
unsafe extern "thiscall" fn choose_target(address: u32, towns: u32) {
    let ship = ShipPtr::new(address);
    if !belongs_to_competitor(&ship) {
        let original: unsafe extern "thiscall" fn(u32, u32) = mem::transmute(CHOOSE_TARGET);
        return original(address, towns);
    }
    // Without a target the ship stays and tries again after a day, as in the original.
    let target = best_target(&ship).unwrap_or_else(|| ship.get(SHIP_TOWN));
    ship.set(SHIP_TARGET, &target);
    ship.set(SHIP_DESTINATION, &target);
}

unsafe fn matches(address: u32, expected: &[u8]) -> bool {
    slice::from_raw_parts(address as *const u8, expected.len()) == expected
}

fn call(address: u32, target: u32) -> [u8; 5] {
    let [a, b, c, d] = get_rel32_from_absolute(address, target);
    [0xe8, a, b, c, d]
}

#[no_mangle]
pub unsafe extern "C" fn start() -> u32 {
    p3_api::mods::init_mod();

    if !matches(CHOOSE_TARGET_CALL, &call(CHOOSE_TARGET_CALL, CHOOSE_TARGET)) {
        error!("Unsupported executable");
        return 1;
    }
    if let Err(e) = replace_slice_rwx(CHOOSE_TARGET_CALL, &call(CHOOSE_TARGET_CALL, choose_target as *const () as u32)) {
        error!("Failed to deploy patch: {e:?}");
        return 2;
    }
    debug!("Competitor trade targets installed");
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_competitors_change() {
        assert!(is_competitor(1));
        // Town traders are created as 5 or 7, depending on a flag of their town (`0x5425a8`).
        assert!([TYPE_PLAYER, 5, 7].into_iter().all(|t| !is_competitor(t)));
    }
}

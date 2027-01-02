//! What a round trip to a town is worth.

/// Both ports of a round trip: 269 ticks at the quay and 64 each to enter and to leave, twice.
const DAYS_IN_PORT: f32 = 2.0 * 397.0 / 256.0;

/// The town matrix holds days for a ship of this speed, rounded down after adding 1.125.
const MATRIX_SPEED: f32 = 520.0;
const MATRIX_SURPLUS: f32 = 0.6;
const SHORTEST_TRIP: f32 = 0.3;

/// A ware that can be bought in one town and sold in the other with a profit.
#[derive(Clone, Copy, Debug)]
pub struct Offer {
    pub amount: i32,
    /// Profit per unit in parts of the base price.
    pub margin: f32,
    pub base_price: f32,
    /// The game loads the wares with the highest margin times this factor first.
    pub weight: f32,
}

/// Profit of what fits into the hold, loaded in the order of the game (`0x519920`).
pub fn value_of_load(mut offers: Vec<Offer>, hold: i32) -> f32 {
    offers.retain(|offer| offer.amount > 0 && offer.margin.is_finite());
    offers.sort_by(|a, b| (b.weight * b.margin).total_cmp(&(a.weight * a.margin)));
    let mut room = hold.max(0);
    let mut value = 0.0;
    for offer in offers {
        let amount = offer.amount.min(room);
        value += amount as f32 * offer.margin * offer.base_price;
        room -= amount;
    }
    value
}

/// Real duration of one way. The game's own function for this (`0x516ab0`) takes the days of the
/// matrix for sixteenths of a day and says 1 for every town.
pub fn days_at_sea(matrix_days: u8, speed: u16) -> f32 {
    (f32::from(matrix_days) - MATRIX_SURPLUS).max(SHORTEST_TRIP) * MATRIX_SPEED / f32::from(speed.max(1))
}

/// Profit per day, shared with the other competitors' ships that trade with the same town.
pub fn rating(value: f32, days_one_way: f32, other_ships: u32) -> f32 {
    value / (2.0 * days_one_way + DAYS_IN_PORT) / (1 + other_ships) as f32
}

/// The best rated town. None if no trip makes a profit. The lowest index wins a tie, as in the game.
pub fn best_town(ratings: impl IntoIterator<Item = (u8, f32)>) -> Option<u8> {
    let mut best = (None, 0.0);
    for (town, rating) in ratings {
        if rating > best.1 {
            best = (Some(town), rating);
        }
    }
    best.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(amount: i32, margin: f32, base_price: f32, weight: f32) -> Offer {
        Offer {
            amount,
            margin,
            base_price,
            weight,
        }
    }

    #[test]
    fn only_what_fits_counts() {
        assert_eq!(value_of_load(vec![offer(1000, 0.5, 2.0, 9.0)], 400), 400.0);
        assert_eq!(value_of_load(vec![offer(100, 0.5, 2.0, 9.0)], 400), 100.0);
        assert_eq!(value_of_load(vec![], 400), 0.0);
        assert_eq!(value_of_load(vec![offer(1000, 0.5, 2.0, 9.0)], -5), 0.0);
    }

    #[test]
    fn loads_in_the_order_of_the_game() {
        // 0.5 * 16 comes before 0.8 * 9, although the second one is worth more.
        let offers = vec![offer(300, 0.8, 1.0, 9.0), offer(300, 0.5, 1.0, 16.0)];
        assert_eq!(value_of_load(offers, 300), 150.0);
    }

    #[test]
    fn broken_margins_are_ignored() {
        let offers = vec![offer(300, f32::NAN, 1.0, 9.0), offer(300, f32::INFINITY, 1.0, 9.0), offer(100, 0.5, 1.0, 9.0)];
        assert_eq!(value_of_load(offers, 1000), 50.0);
    }

    #[test]
    fn distance_counts() {
        // Newcastle to Lübeck is 6 in the matrix and takes a Kogge 5.6 days.
        assert!((days_at_sea(6, 520) - 5.4).abs() < 0.01);
        assert!(days_at_sea(6, 693) < days_at_sea(6, 520));
        assert!(days_at_sea(0, 693) > 0.0);
        assert!(days_at_sea(6, 0).is_finite());
        assert!(rating(1000.0, 1.0, 0) > rating(1000.0, 6.0, 0));
    }

    #[test]
    fn ships_share_a_town() {
        assert_eq!(rating(900.0, 2.0, 2) * 3.0, rating(900.0, 2.0, 0));
    }

    #[test]
    fn best_town_needs_a_profit() {
        assert_eq!(best_town([(0, 1.0), (5, 3.0), (7, 3.0), (9, 2.0)]), Some(5));
        assert_eq!(best_town([(0, 0.0), (5, -1.0), (7, f32::NAN)]), None);
        assert_eq!(best_town([]), None);
    }
}

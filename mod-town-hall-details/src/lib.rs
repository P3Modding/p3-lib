use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use log::debug;
use p3_api::{data::class48::Class48Ptr, game_world::GAME_WORLD_PTR, ui::ui_town_hall_window::UITownHallWindowPtr};
use pages::{aldermans_office, details};

pub(crate) mod ffi;
pub(crate) mod pages;

/// The game's slow speed has about three ticks per second, so there every tick is shown.
const REFRESH_INTERVAL: Duration = Duration::from_millis(200);
/// When the shown data was last compared, and the game time it was from.
static LAST_REFRESH: Mutex<Option<(Instant, u32)>> = Mutex::new(None);

/// Runs once per frame. Redraws the window when the shown data changed; the update that follows does so when the time of
/// the last redraw is 0.
pub(crate) unsafe fn handle_update() {
    let window = UITownHallWindowPtr::new();
    let selected_page = window.get_selected_page();
    if !window.is_visible() || (selected_page != -1 && selected_page != 7) {
        return;
    }

    let now = GAME_WORLD_PTR.get_game_time_raw();
    let mut last_refresh = LAST_REFRESH.lock().unwrap();
    if let Some((instant, game_time)) = *last_refresh {
        if game_time == now || instant.elapsed() < REFRESH_INTERVAL {
            return;
        }
    }
    *last_refresh = Some((Instant::now(), now));

    // The alderman page shows the remaining time, which changes with every tick.
    if selected_page == 7 || details::refresh() {
        window.set_field_1930_timestamp(0);
    }
}

pub(crate) unsafe fn handle_open() {
    debug!("handle_open");
    let class48 = Class48Ptr::new();
    class48.set_ignore_below_gradient(0);
    class48.set_gradient_y(0);
    details::refresh();
    UITownHallWindowPtr::new().set_field_1930_timestamp(0);
}

pub(crate) unsafe fn handle_set_selected_page(page: u32) {
    debug!("handle_set_selected_page");
    if page == 7 {
        let class48 = Class48Ptr::new();
        class48.set_ignore_below_gradient(0);
        class48.set_gradient_y(0);
    }
}

pub(crate) unsafe fn handle_selected_page_switch() -> i32 {
    let window = UITownHallWindowPtr::new();
    let selected_page = window.get_selected_page();

    if selected_page == -1 {
        details::draw_page(window);
    } else if selected_page == 7 {
        aldermans_office::draw_page(window);
    }

    selected_page
}

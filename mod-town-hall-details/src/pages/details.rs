use num_traits::cast::FromPrimitive;
use p3_api::{
    data::{ddraw_set_constant_color, ddraw_set_text_mode, enums::WareId, fill_p3_string, render_window_title, ui_render_text_at},
    game_world::GAME_WORLD_PTR,
    ui::{font, ui_town_hall_window::UITownHallWindowPtr},
};
use std::{
    ffi::{CStr, CString},
    sync::Mutex,
};

const COL_OFFSETS: &[i32; 4] = &[90, 180, 270, 360];
pub static TITLE: &CStr = c"Details";
pub static GOODS: &CStr = c"Goods";
pub static STOCK: &CStr = c"Stock";
pub static CONSUMPTION: &CStr = c"Consumption";
pub static RATIO: &CStr = c"Ratio";

/// The shown data. It only changes together with a full redraw, because in between the game redraws parts of the window,
/// which must show the same numbers as the rest.
static SNAPSHOT: Mutex<Option<[HanseaticWareData; 20]>> = Mutex::new(None);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct HanseaticWareData {
    total_wares: i32,
    total_consumption: i32,
    ware: usize,
}

impl HanseaticWareData {
    fn get_ratio(&self) -> i32 {
        if self.total_consumption >= 1024 {
            self.total_wares / (self.total_consumption >> 10)
        } else {
            0
        }
    }
}

unsafe fn collect_hanse_data() -> [HanseaticWareData; 20] {
    let mut hanse_data: [HanseaticWareData; 20] = Default::default();
    let towns_count = GAME_WORLD_PTR.get_towns_count();

    for town_index in 0..towns_count {
        let town = GAME_WORLD_PTR.get_town(town_index as _);
        let stock = town.get_storage().get_wares();
        let consumption_citizens = town.get_daily_consumptions_citizens();
        let consumption_businesses = town.get_storage().get_daily_consumptions_businesses();
        let unknown_stock = town.get_unknown_stock();
        for ware in 0..20 {
            hanse_data[ware].total_wares += stock[ware] + unknown_stock[ware];
            hanse_data[ware].total_consumption += consumption_citizens[ware];
            hanse_data[ware].total_consumption += consumption_businesses[ware];
            hanse_data[ware].ware = ware;
        }

        let mut office_index = town.get_first_office_index();
        while office_index < GAME_WORLD_PTR.get_offices_count() {
            let office = GAME_WORLD_PTR.get_office(office_index);
            let office_stock = office.get_storage().get_wares();
            let office_consumption = office.get_storage().get_daily_consumptions_businesses();
            for ware in 0..20 {
                hanse_data[ware].total_wares += office_stock[ware];
                hanse_data[ware].total_consumption += office_consumption[ware];
            }
            office_index = office.get_next_office_in_town_index();
        }
    }
    hanse_data.sort_by_key(|a| a.get_ratio());
    hanse_data
}

/// Reads the current data and returns whether it differs from the shown data.
pub(crate) unsafe fn refresh() -> bool {
    let data = Some(collect_hanse_data());
    let mut snapshot = SNAPSHOT.lock().unwrap();
    let changed = *snapshot != data;
    *snapshot = data;
    changed
}

pub(crate) unsafe fn draw_page(window: UITownHallWindowPtr) {
    let hanse_data = *SNAPSHOT.lock().unwrap().get_or_insert_with(|| collect_hanse_data());

    let mut title_p3_string: u32 = 0;
    fill_p3_string((&mut title_p3_string) as *mut _ as _, TITLE.to_bytes());
    render_window_title(title_p3_string as _, window.address as _);

    ddraw_set_constant_color(0xff000000);
    ddraw_set_text_mode(2);
    let x = window.get_x();
    let mut y = window.get_y() + 60;

    font::ddraw_set_font(font::get_header_font());
    ui_render_text_at(x + COL_OFFSETS[0], y, GOODS.to_bytes());
    ui_render_text_at(x + COL_OFFSETS[1], y, STOCK.to_bytes());
    ui_render_text_at(x + COL_OFFSETS[2], y, CONSUMPTION.to_bytes());
    ui_render_text_at(x + COL_OFFSETS[3], y, RATIO.to_bytes());
    y += 20;

    let mut effective_prods_count = 0;
    font::ddraw_set_font(font::get_normal_font());
    let mut has_meat_or_leather = false;
    for data in &hanse_data {
        let ware = WareId::from_usize(data.ware).unwrap();
        let ratio = data.get_ratio();
        if data.total_consumption < 1024 {
            ddraw_set_constant_color(0xFFD3D3D3);
        } else if effective_prods_count < 3 {
            ddraw_set_constant_color(0xFF7CFC00);
            if ware == WareId::Meat || ware == WareId::Leather {
                if !has_meat_or_leather {
                    effective_prods_count += 1;
                    has_meat_or_leather = true;
                }
            } else {
                effective_prods_count += 1;
            }
        } else {
            ddraw_set_constant_color(0xFF000000);
        }
        if ware == WareId::Spices {
            ddraw_set_constant_color(0xFF660000);
        }
        ui_render_text_at(x + COL_OFFSETS[0], y, CString::new(format!("{ware:?}")).unwrap().to_bytes());
        ui_render_text_at(x + COL_OFFSETS[1], y, CString::new(format!("{}", data.total_wares)).unwrap().to_bytes());
        ui_render_text_at(x + COL_OFFSETS[2], y, CString::new(format!("{}", data.total_consumption)).unwrap().to_bytes());
        ui_render_text_at(x + COL_OFFSETS[3], y, CString::new(format!("{}", ratio)).unwrap().to_bytes());

        y += 20;
    }
}

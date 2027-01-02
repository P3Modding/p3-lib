use hooklet::windows::x86::{get_rel32_from_absolute, replace_slice_rwx, HookError};
use log::{debug, error, info};
use p3_api::{data::class27::Class27Ptr, data::p3_ptr::P3Pointer, game_world::GAME_WORLD_PTR, operations::OPERATIONS_PTR as OPS};
use std::{
    fs, mem,
    path::Path,
    slice,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, OnceLock,
    },
    time::Instant,
};

use crate::{
    config::Config,
    history::{finish, is_complete, make_room, Month, Monthly},
};

const CONFIG_FILE: &str = "./mods/autosave_history.ini";

/// `call 0x5472f0` in the handler of operation 0xc2, the only call: `save(operation)`. The
/// operation holds the sender, -1 for the autosave, and up to 12 characters of the name. The
/// function returns 0 even if it could not write the files.
const SAVE_CALL: u32 = 0x5469d7;
const SAVE: u32 = 0x5472f0;
const OPERATION_SAVE: u32 = 0xc2;
const SENDER_AUTOSAVE: i32 = -1;

/// `call 0x546620` in the main loop of a running game, the only call. Sends the autosave when it
/// is due.
const TIMER_CALL: u32 = 0x546898;
const TIMER: u32 = 0x546620;
const ENQUEUE_OPERATION: u32 = 0x54aa70;

/// Conditions of the game for an autosave (`0x5466c2`).
const OPS_COUNT: u32 = 0x56;
const OPS_COUNT_MAX: u16 = 0x34;
const STATUS_RUNNING: u32 = 0x10;
const STATUS_NETWORK: u32 = 0x0c;
const OPS_SPEED: u32 = 0x92c;
const SPEED_NO_AUTOSAVE: u32 = 2;

/// `set_interval(option)`: writes the milliseconds for each option except "off".
/// The constants are at offset 6 of `mov [ecx + 0x944], n`.
const INTERVALS: [(u32, u32); 5] = [
    (0x549bbd, 3 * 60_000),
    (0x549bca, 5 * 60_000),
    (0x549bd7, 10 * 60_000),
    (0x549be4, 15 * 60_000),
    (0x549bf1, 30 * 60_000),
];
const SET_INTERVAL: [u8; 6] = [0xc7, 0x81, 0x44, 0x09, 0, 0];

/// One byte per virtual key code: bit 1 while the key is down, bit 0 from each key message on
/// until somebody clears it.
const KEYS: u32 = 0x6dcbc0;
const KEY_MESSAGE: u8 = 1;
const KEY_DOWN: u8 = 2;

const TICKER: u32 = 0x42bb20;
const TICKER_CODE: &[u8] = b"\x6a\xff\x68\xc1\xd1\x65\x00";
const TICKER_WINDOW: *const u32 = 0x6e51ac as _;
const ASSIGN_STRING: u32 = 0x64f313;
const ASSIGN_STRING_CODE: &[u8] = b"\x56\x57\x8b\x7c\x24\x0c\x8b\xf1";
const EMPTY_STRING: *const u32 = 0x6c7ccc as _;

/// Settings of the running game. The byte at 0x0d is its kind.
const GAME_SETTINGS: *const u32 = 0x6cc3e8 as _;
const GAME_KIND: u32 = 0x0d;

const AUTOSAVE: &str = "AUTO";
const QUICKSAVE: &str = "QUICK";

static CONFIG: OnceLock<Config> = OnceLock::new();
static MONTHLY: Mutex<Option<Monthly>> = Mutex::new(None);
static QUICKSAVE_KEY_HELD: AtomicBool = AtomicBool::new(false);

/// 20 bytes, like all operations.
#[repr(C)]
struct SaveOperation {
    opcode: u32,
    sender: i32,
    name: [u8; 12],
}

impl SaveOperation {
    fn new(name: &str) -> Self {
        let mut bytes = [0; 12];
        for (to, from) in bytes.iter_mut().zip(name.bytes()) {
            *to = from;
        }
        Self {
            opcode: OPERATION_SAVE,
            sender: SENDER_AUTOSAVE,
            name: bytes,
        }
    }

    /// The name, if the savegame has a history. Savegames of the player are none of our business,
    /// whatever they are called.
    fn with_history(&self) -> Option<&'static str> {
        let end = self.name.iter().position(|&c| c == 0).unwrap_or(self.name.len());
        [AUTOSAVE, QUICKSAVE]
            .into_iter()
            .find(|name| self.sender == SENDER_AUTOSAVE && name.as_bytes() == &self.name[..end])
    }
}

/// The folder the game saves to (`0x54738d`).
fn save_folder(kind: u8) -> Option<&'static Path> {
    match kind {
        0..=2 => Some(Path::new("Save/Mehr")),
        3 => Some(Path::new("Save/Ein")),
        5 => Some(Path::new("Save/Kam")),
        _ => None,
    }
}

unsafe fn current_save_folder() -> Option<&'static Path> {
    let settings = *GAME_SETTINGS;
    (settings != 0).then(|| save_folder(*((settings + GAME_KIND) as *const u8))).flatten()
}

/// Shows a message at the top of the screen.
unsafe fn ticker(text: &str) {
    let ui = Class27Ptr::new();
    if ui.address == 0 || *TICKER_WINDOW == 0 {
        return;
    }
    // The ticker takes an MFC CString by value and releases it on return.
    let mut string = *EMPTY_STRING;
    let assign: unsafe extern "thiscall" fn(&mut u32, usize, *const u8) = mem::transmute(ASSIGN_STRING);
    let show: unsafe extern "thiscall" fn(u32, u32) = mem::transmute(TICKER);
    assign(&mut string, text.len(), text.as_ptr());
    show(ui.address, string);
}

/// Replaces the call of `0x5472f0`.
unsafe extern "thiscall" fn save(ops: u32, operation: *const SaveOperation) -> u8 {
    let original: unsafe extern "thiscall" fn(u32, *const SaveOperation) -> u8 = mem::transmute(SAVE);
    let (Some(name), Some(folder), Some(config)) = ((*operation).with_history(), current_save_folder(), CONFIG.get()) else {
        return original(ops, operation);
    };
    let keep = config.history - 1;
    if let Err(e) = make_room(folder, name, keep) {
        // The game overwrites the last one then, as it always did.
        error!("Failed to move the older savegames of {name}: {e}");
    }
    let start = Instant::now();
    let result = original(ops, operation);
    let duration = start.elapsed();
    let saved = finish(folder, name, keep).unwrap_or_else(|e| {
        error!("Failed to clean up the savegames of {name}: {e}");
        is_complete(folder, name)
    });
    if saved {
        info!("{name} saved in {} ms", duration.as_millis());
    } else {
        error!("{name} was not saved");
    }
    if name == QUICKSAVE {
        ticker(if saved { "Quicksave done." } else { "The quicksave failed." });
    } else if saved && config.months > 0 {
        let month = Month::from_ticks(GAME_WORLD_PTR.get_game_time_raw());
        if let Ok(mut monthly) = MONTHLY.lock() {
            if let Err(e) = monthly.get_or_insert_with(Monthly::default).update(folder, name, month, config.months) {
                error!("Failed to keep the autosave of {month:?}: {e}");
            }
        }
    }
    result
}

/// True once per key press. Windows repeats the message while the key is down.
fn is_new_press(state: u8, held: &AtomicBool) -> bool {
    let was_held = held.swap(state & KEY_DOWN != 0, Ordering::Relaxed);
    state & KEY_MESSAGE != 0 && !was_held
}

unsafe fn quicksave_requested() -> bool {
    let Some(key) = CONFIG.get().and_then(|config| config.quicksave) else {
        return false;
    };
    let state = (KEYS + key) as *mut u8;
    let pressed = is_new_press(*state, &QUICKSAVE_KEY_HELD);
    *state &= !KEY_MESSAGE;
    pressed
}

/// A quicksave in a network game would save on the computers of all players.
unsafe fn can_save() -> bool {
    OPS.get_status() & (STATUS_RUNNING | STATUS_NETWORK) == STATUS_RUNNING
        && OPS.get::<u16>(OPS_COUNT) < OPS_COUNT_MAX
        && OPS.get::<u32>(OPS_SPEED) != SPEED_NO_AUTOSAVE
}

/// Replaces the call of `0x546620`.
unsafe extern "thiscall" fn timer(ops: u32) {
    let original: unsafe extern "thiscall" fn(u32) = mem::transmute(TIMER);
    original(ops);
    if quicksave_requested() && can_save() {
        debug!("Quicksave");
        let enqueue: unsafe extern "thiscall" fn(u32, *const SaveOperation) = mem::transmute(ENQUEUE_OPERATION);
        enqueue(ops, &SaveOperation::new(QUICKSAVE));
    }
}

unsafe fn matches(address: u32, expected: &[u8]) -> bool {
    slice::from_raw_parts(address as *const u8, expected.len()) == expected
}

fn call(address: u32, target: u32) -> [u8; 5] {
    let [a, b, c, d] = get_rel32_from_absolute(address, target);
    [0xe8, a, b, c, d]
}

unsafe fn is_supported() -> bool {
    matches(SAVE_CALL, &call(SAVE_CALL, SAVE))
        && matches(TIMER_CALL, &call(TIMER_CALL, TIMER))
        && matches(TICKER, TICKER_CODE)
        && matches(ASSIGN_STRING, ASSIGN_STRING_CODE)
        && INTERVALS
            .iter()
            .all(|&(address, interval)| matches(address, &SET_INTERVAL) && matches(address + 6, &interval.to_le_bytes()))
}

unsafe fn install(config: &Config) -> Result<(), HookError> {
    if config.interval > 0 {
        for (address, _) in INTERVALS {
            replace_slice_rwx(address + 6, &(config.interval * 60_000).to_le_bytes())?;
        }
    }
    replace_slice_rwx(SAVE_CALL, &call(SAVE_CALL, save as *const () as u32))?;
    replace_slice_rwx(TIMER_CALL, &call(TIMER_CALL, timer as *const () as u32))?;
    Ok(())
}

#[no_mangle]
pub unsafe extern "C" fn start() -> u32 {
    p3_api::mods::init_mod();

    if !is_supported() {
        error!("Unsupported executable");
        return 1;
    }
    let config = fs::read(CONFIG_FILE).map_or_else(
        |e| {
            info!("No settings in {CONFIG_FILE}, using the defaults: {e}");
            Config::default()
        },
        |text| Config::parse(&String::from_utf8_lossy(&text)),
    );
    let _ = CONFIG.set(config);
    if let Err(e) = install(&config) {
        error!("Failed to deploy patch: {e:?}");
        return 2;
    }
    debug!("Autosave history installed: {config:?}");
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operation_matches_the_autosave_of_the_game() {
        // 0x5466ea: 0xc2, -1, "AUTO", 0, 0
        let expected = [0xc2, u32::MAX, 0x4f545541, 0, 0];
        let operation: [u32; 5] = unsafe { mem::transmute(SaveOperation::new(AUTOSAVE)) };
        assert_eq!(operation, expected);
    }

    #[test]
    fn only_automatic_savegames_have_a_history() {
        assert_eq!(SaveOperation::new("AUTO").with_history(), Some(AUTOSAVE));
        assert_eq!(SaveOperation::new("QUICK").with_history(), Some(QUICKSAVE));
        for name in ["", "AUTO-1", "AUT", "auto", "QUICKSAVE", "nachTonsbe27"] {
            assert_eq!(SaveOperation::new(name).with_history(), None, "{name}");
        }
        let by_the_player = SaveOperation {
            sender: 0,
            ..SaveOperation::new("AUTO")
        };
        assert_eq!(by_the_player.with_history(), None);
    }

    #[test]
    fn one_quicksave_per_key_press() {
        let held = AtomicBool::new(false);
        let presses = |states: &[u8]| states.iter().filter(|&&state| is_new_press(state, &held)).count();
        assert_eq!(presses(&[0, 0]), 0);
        // Down, repeated by Windows, up.
        assert_eq!(presses(&[3, 2, 2, 3, 2, 3, 0]), 1);
        // Down and up between two looks.
        assert_eq!(presses(&[1, 0]), 1);
        assert_eq!(presses(&[3, 0, 3, 0]), 2);
    }

    #[test]
    fn folders_of_the_game() {
        let folders = [1, 2, 3, 4, 5].map(|kind| save_folder(kind).and_then(Path::to_str));
        assert_eq!(folders, [Some("Save/Mehr"), Some("Save/Mehr"), Some("Save/Ein"), None, Some("Save/Kam")]);
    }
}

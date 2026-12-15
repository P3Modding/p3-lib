use hooklet::windows::x86::{hook_call_rel32, replace_slice_rwx, CallRel32Hook};
use p3_api::{game_world::GAME_WORLD_ADDRESS, town::TOWN_NAME_PTRS_ADDRESS};
use std::{mem, slice, sync::Mutex};
use windows::Win32::System::{
    LibraryLoader::GetModuleHandleW,
    ProcessStatus::{GetModuleInformation, MODULEINFO},
    Threading::GetCurrentProcess,
};

const ROW: u32 = 0x47d928;
const ORIGINAL_ROW: &[u8; 20] = b"\x8b\x04\x95\x00\xda\x6d\x00\x8b\x54\x24\x50\x50\x51\x55\x52\xe8\xb4\xda\x03\x00";

fn town_name(names: &[*const u8], town: u32) -> Option<*const u8> {
    names.get(town as usize).copied().filter(|name| !name.is_null())
}

unsafe extern "C" fn draw_town(x: i32, y: i32, clip: *mut u8, town: u32) {
    let count = ((GAME_WORLD_ADDRESS + 0x10) as *const u32).read();
    let names = slice::from_raw_parts(TOWN_NAME_PTRS_ADDRESS as *const *const u8, count as usize);
    if let Some(name) = town_name(names, town) {
        let draw: unsafe extern "C" fn(i32, i32, *mut u8, *const u8) = mem::transmute(0x4bb3f0usize);
        draw(x, y, clip, name);
    }
}

fn row_patch() -> [u8; 20] {
    // Pass the zero-extended town ID in EDX instead of indexing the table.
    // Keep the four cdecl arguments and the caller's shared stack cleanup.
    let mut patch = *ORIGINAL_ROW;
    patch[..7].copy_from_slice(b"\x8b\xc2\x90\x90\x90\x90\x90");
    let displacement = (draw_town as *const () as u32).wrapping_sub(ROW + 20);
    patch[16..].copy_from_slice(&displacement.to_le_bytes());
    patch
}

const CALL: u32 = 0xd885a;
const INTERPRETER: usize = 0x4ecf64;
static HOOK: Mutex<Option<CallRel32Hook>> = Mutex::new(None);

// The English and German scripts differ here only in the letter's town operand.
// Match the route selection, letter and following instruction, excluding text offsets.
fn correct_patrol(script: &mut [u8]) {
    if script.get(148..160) == Some(&[0x75, 2, 0, 0, 0x7c, 2, 0, 0, 0x88, 2, 0, 0])
        && script.get(0x275..0x284) == Some(&[0x6f, 10, 11, 12, 0, 18, 8, 0xf7, 2, 0x83, 5, 2, 1, 0, 0])
        && script.get(0x288..0x28c) == Some(&[0x53, 0, 12, 16])
    {
        script[0x27e] = 12;
    }
}

unsafe extern "thiscall" fn run(manager: *mut u8, event: *mut u8) -> u32 {
    let script = event.add(8).cast::<*mut u8>().read_unaligned();
    // A P2M header with 108 entries has a 436-byte offset table. Entry 107
    // starts the text section, after all the instructions we inspect.
    if !script.is_null() && script.cast::<u32>().read_unaligned() == 0x0019006c && script.add(432).cast::<u32>().read_unaligned() == 0x3fb {
        correct_patrol(slice::from_raw_parts_mut(script, 0x3fb));
    }
    let original: unsafe extern "thiscall" fn(*mut u8, *mut u8) -> u32 = mem::transmute(INTERPRETER);
    original(manager, event)
}

#[no_mangle]
pub extern "C" fn start() -> u32 {
    let Ok(mut hook) = HOOK.lock() else { return 1 };
    if hook.is_some() {
        return 0;
    }
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            return 1;
        };
        let mut info = MODULEINFO::default();
        if !GetModuleInformation(GetCurrentProcess(), module, &mut info, mem::size_of::<MODULEINFO>() as u32).as_bool()
            || info.lpBaseOfDll as usize != 0x400000
            || info.SizeOfImage < 0xed4e7
        {
            return 1;
        }
        let base = info.lpBaseOfDll.cast::<u8>();
        if slice::from_raw_parts((ROW - 13) as *const u8, 13) != b"\x8d\x7b\x08\x33\xd2\x8d\x4c\x24\x38\x66\x8b\x57\xfc"
            || slice::from_raw_parts(ROW as *const u8, ORIGINAL_ROW.len()) != ORIGINAL_ROW
            || slice::from_raw_parts(base.add(CALL as usize - 3), 13) != b"\x57\x8b\xce\xe8\x05\x47\x01\x00\xe9\xae\x01\x00\x00"
            || slice::from_raw_parts(base.add(0xed4e1), 6) != b"\x8a\x0c\x90\x88\x4d\x05"
        {
            return 1;
        }
        let Ok(installed) = hook_call_rel32(CALL, run as *const () as u32) else {
            return 1;
        };
        if replace_slice_rwx(ROW, &row_patch()).is_err() {
            return 1;
        }
        *hook = Some(installed);
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mailbox_keeps_edinburgh_and_skips_invalid_towns() {
        let names = [c"Edinburgh".as_ptr().cast(), c"Lubeck".as_ptr().cast(), c"Bremen".as_ptr().cast()];
        assert_eq!(town_name(&names, 0), Some(names[0]));
        assert_eq!(town_name(&names, 1), Some(names[1]));
        assert_eq!(town_name(&names, 2), Some(names[2]));
        assert_eq!(town_name(&names, 3), None);
        assert_eq!(town_name(&[std::ptr::null()], 0), None);
        assert_eq!(town_name(&[names[0]; 40], 130), None);
        assert_eq!(town_name(&names, 255), None);
        assert_eq!(town_name(&[], 1), None);
    }

    #[test]
    fn corrects_only_the_destination_operand() {
        let mut script = [0; 0x3fb];
        for (index, offset) in [(36, 0x275u32), (37, 0x27c), (38, 0x288)] {
            let start = 4 + index * 4;
            script[start..start + 4].copy_from_slice(&offset.to_le_bytes());
        }
        script[0x275..0x28c].copy_from_slice(b"\x6f\x0a\x0b\x0c\x00\x12\x08\xf7\x02\x83\x05\x02\x01\x00\x00\xf3\x06\x00\x00\x53\x00\x0c\x10");
        let mut other = script;
        other[0x275] = 0;
        let before = other;
        correct_patrol(&mut other);
        assert_eq!(other, before);

        let mut expected = script;
        expected[0x27e] = 12;
        correct_patrol(&mut script);
        assert_eq!(script, expected);
        correct_patrol(&mut script);
        assert_eq!(script, expected);
    }
}

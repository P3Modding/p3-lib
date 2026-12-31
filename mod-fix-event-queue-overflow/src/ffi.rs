use hooklet::windows::x86::replace_slice_rwx;
use log::{debug, error};
use std::slice;

/// Part of `0x53f8b0`, which schedules the yearly event of type 0x1f. The loop stores the index of
/// every town without flag 0x40 in the 16 data bytes of the event and does not check the space.
///
/// ```text
///          original                              patched
/// 53f91a   xor  esi, esi                         mov  esi, [0x6de508]     ; towns
/// 53f91c   mov  bl, 0x40
/// 53f91e   mov  edi, [0x6de508]                                           ; 53f920 mov bl, 0x40
/// 53f922                                         test [esi+0x2c8], bl
/// 53f924   test [esi+edi+0x2c8], bl
/// 53f928                                         jne  53f934
/// 53f92a                                         mov  [eax+edx+8], cl
/// 53f92b   jne  53f932
/// 53f92d   mov  [eax+edx+8], cl
/// 53f92e                                         inc  edx
/// 53f92f                                         cmp  edx, 8
/// 53f931   inc  edx
/// 53f932   mov  edi, [0x6de4b0]                  je   53f943              ; the list is full
/// 53f934                                         inc  ecx
/// 53f935                                         add  esi, 0x9f8
/// 53f938   inc  ecx
/// 53f939   add  esi, 0x9f8
/// 53f93b                                         cmp  ecx, [0x6de4b0]     ; town count
/// 53f93f   cmp  ecx, edi
/// 53f941   jb   53f91e                           jb   53f922
/// 53f943
/// ```
///
/// EDI and ESI are loaded again before their next use.
const FILL_LIST: u32 = 0x53f91a;
const FILL_LIST_ORIGINAL: &[u8; 41] = b"\x33\xf6\xb3\x40\x8b\x3d\x08\xe5\x6d\x00\x84\x9c\x3e\xc8\x02\x00\x00\x75\x05\x88\x4c\x10\x08\x42\x8b\x3d\xb0\xe4\x6d\x00\x41\x81\xc6\xf8\x09\x00\x00\x3b\xcf\x72\xdb";
const FILL_LIST_PATCHED: &[u8; 41] = b"\x8b\x35\x08\xe5\x6d\x00\xb3\x40\x84\x9e\xc8\x02\x00\x00\x75\x0a\x88\x4c\x10\x08\x42\x83\xfa\x08\x74\x0f\x41\x81\xc6\xf8\x09\x00\x00\x3b\x0d\xb0\xe4\x6d\x00\x72\xdf";

unsafe fn matches(address: u32, expected: &[u8]) -> bool {
    slice::from_raw_parts(address as *const u8, expected.len()) == expected
}

#[no_mangle]
pub unsafe extern "C" fn start() -> u32 {
    let _ = log::set_logger(&win_dbg_logger::DEBUGGER_LOGGER);
    log::set_max_level(log::LevelFilter::Debug);

    if !matches(FILL_LIST, FILL_LIST_ORIGINAL) {
        error!("Unsupported executable");
        return 1;
    }
    if let Err(e) = replace_slice_rwx(FILL_LIST, FILL_LIST_PATCHED) {
        error!("Failed to deploy patch: {e:?}");
        return 2;
    }
    debug!("Event queue overflow fix installed");
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patched_jumps_reach_their_targets() {
        let target = |offset: usize| {
            let displacement = i32::from(FILL_LIST_PATCHED[offset + 1] as i8);
            FILL_LIST.wrapping_add_signed(offset as i32 + 2 + displacement)
        };
        let end = FILL_LIST + FILL_LIST_PATCHED.len() as u32;
        assert_eq!(end, 0x53f943);
        assert_eq!((FILL_LIST_PATCHED[14], target(14)), (0x75, 0x53f934));
        assert_eq!((FILL_LIST_PATCHED[24], target(24)), (0x74, end));
        assert_eq!((FILL_LIST_PATCHED[39], target(39)), (0x72, 0x53f922));
    }
}

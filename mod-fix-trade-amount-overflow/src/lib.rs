use hooklet::windows::x86::replace_slice_rwx;
use log::{debug, error};
use std::slice;

/// The end of `0x52f030`, which tells the AI how much of a ware is worth carrying from one town to another.
/// `a` is the amount that is still in question, `b` and `c` are limits of the two markets.
///
/// ```text
///          original                              patched
/// 52f3ab   imul eax, ecx      ; a * b, 32 bits   imul ecx           ; edx:eax = a * b, 64 bits
///                                                nop
/// 52f3ae   sub  ecx, esi
/// 52f3b0   mov  esi, [esp+0x30]
/// 52f3b4   cdq                ; edx = sign       nop                ; edx is already right
/// 52f3b5   add  ecx, esi      ; c
/// 52f3b7   idiv ecx           ; edx:eax / c      idiv ecx
/// ```
///
/// `idiv` cannot overflow: `c = b + (limit_1 - (limit_0 + limit_1) / 2)` is never smaller than `b`, so the
/// result is never larger than `a`.
const AMOUNT: u32 = 0x52f3ab;
const AMOUNT_ORIGINAL: &[u8; 14] = b"\x0f\xaf\xc1\x2b\xce\x8b\x74\x24\x30\x99\x03\xce\xf7\xf9";
const AMOUNT_PATCHED: &[u8; 14] = b"\xf7\xe9\x90\x2b\xce\x8b\x74\x24\x30\x90\x03\xce\xf7\xf9";

unsafe fn matches(address: u32, expected: &[u8]) -> bool {
    slice::from_raw_parts(address as *const u8, expected.len()) == expected
}

#[no_mangle]
pub unsafe extern "C" fn start() -> u32 {
    let _ = log::set_logger(&win_dbg_logger::DEBUGGER_LOGGER);
    log::set_max_level(log::LevelFilter::Debug);

    if !matches(AMOUNT, AMOUNT_ORIGINAL) {
        error!("Unsupported executable");
        return 1;
    }
    if let Err(e) = replace_slice_rwx(AMOUNT, AMOUNT_PATCHED) {
        error!("Failed to deploy patch: {e:?}");
        return 2;
    }
    debug!("Trade amount overflow fix installed");
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::arch::asm;

    /// Runs the patched or the original instructions on the CPU, with `c - b` split as in the game.
    fn run(patched: bool, a: i32, b: i32, limit_1: i32, low: i32) -> i32 {
        let result: i32;
        unsafe {
            if patched {
                asm!("imul ecx", "nop", "sub ecx, {low:e}", "nop", "add ecx, {one:e}", "idiv ecx",
                    low = in(reg) low, one = in(reg) limit_1, inout("eax") a => result, inout("ecx") b => _, out("edx") _);
            } else {
                asm!("imul eax, ecx", "sub ecx, {low:e}", "cdq", "add ecx, {one:e}", "idiv ecx",
                    low = in(reg) low, one = in(reg) limit_1, inout("eax") a => result, inout("ecx") b => _, out("edx") _);
            }
        }
        result
    }

    #[test]
    fn only_the_multiplication_and_cdq_change() {
        let changed: Vec<_> = (0..AMOUNT_ORIGINAL.len()).filter(|&i| AMOUNT_ORIGINAL[i] != AMOUNT_PATCHED[i]).collect();
        assert_eq!(changed, [0, 1, 2, 9]);
    }

    #[test]
    fn small_amounts_stay_the_same() {
        for (a, b) in [(0, 20_000), (1, 1), (30_000, 40_000), (46_340, 46_340)] {
            assert_eq!(run(true, a, b, 60_000, 45_000), run(false, a, b, 60_000, 45_000));
        }
    }

    #[test]
    fn large_amounts_no_longer_wrap() {
        for (a, b, limit_1, low) in [
            (100_000, 50_000, 80_000, 60_000),
            (2_000_000, 900_000, 1_500_000, 1_200_000),
            (i32::MAX, 500_000, 7, 7),
        ] {
            let exact = a as i64 * b as i64 / (b as i64 - low as i64 + limit_1 as i64);
            assert_eq!(run(true, a, b, limit_1, low) as i64, exact);
            assert_ne!(run(false, a, b, limit_1, low) as i64, exact);
        }
    }
}

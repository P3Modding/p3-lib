use hooklet::windows::x86::replace_slice_rwx;
use log::{debug, error};
use std::slice;

/// Part of `0x52f030`, which estimates for the AI what a ware costs in a town that runs low.
/// The price rises from 1.0 to 1.5 times the base price while the stock falls from limit 1 to limit 0.
///
/// ```text
///          original                              patched
/// 52f309   fld  [limit_1 - stock]
/// 52f30d   fadd [1.5 - 1.0]                      fmul [1.5 - 1.0]
/// 52f321   fld  [result]
/// 52f325   fdiv [limit_1 - limit_0]
/// 52f32d   fld  [1.0]
/// 52f333   fadd [result]
/// ```
///
/// The two other branches, `0x52f21a` and `0x52f281`, multiply at this point.
const PRICE_SLOPE: u32 = 0x52f309;
const PRICE_SLOPE_ORIGINAL: &[u8; 8] = b"\xd9\x44\x24\x2c\xd8\x44\x24\x28";
const PRICE_SLOPE_PATCHED: &[u8; 8] = b"\xd9\x44\x24\x2c\xd8\x4c\x24\x28";

unsafe fn matches(address: u32, expected: &[u8]) -> bool {
    slice::from_raw_parts(address as *const u8, expected.len()) == expected
}

#[no_mangle]
pub unsafe extern "C" fn start() -> u32 {
    let _ = log::set_logger(&win_dbg_logger::DEBUGGER_LOGGER);
    log::set_max_level(log::LevelFilter::Debug);

    if !matches(PRICE_SLOPE, PRICE_SLOPE_ORIGINAL) {
        error!("Unsupported executable");
        return 1;
    }
    if let Err(e) = replace_slice_rwx(PRICE_SLOPE, PRICE_SLOPE_PATCHED) {
        error!("Failed to deploy patch: {e:?}");
        return 2;
    }
    debug!("Trade price estimate fix installed");
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_fadd_becomes_fmul() {
        let changed: Vec<_> = (0..8).filter(|&i| PRICE_SLOPE_ORIGINAL[i] != PRICE_SLOPE_PATCHED[i]).collect();
        assert_eq!(changed, [5]);
        // d8 /0 is fadd, d8 /1 is fmul. The operand stays the same.
        let operation = |modrm: u8| (modrm >> 3) & 7;
        assert_eq!((operation(PRICE_SLOPE_ORIGINAL[5]), operation(PRICE_SLOPE_PATCHED[5])), (0, 1));
        assert_eq!(PRICE_SLOPE_ORIGINAL[5] & 0xc7, PRICE_SLOPE_PATCHED[5] & 0xc7);
    }
}

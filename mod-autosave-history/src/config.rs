//! The settings in `autosave_history.ini`.

use log::warn;

const VK_F1: u32 = 0x70;
/// F5 to F8 and F12 belong to the game.
const FREE_KEYS: [u32; 7] = [1, 2, 3, 4, 9, 10, 11];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// Autosaves to keep, the newest included.
    pub history: u32,
    /// Monthly autosaves to keep, 0 for none.
    pub months: usize,
    /// Minutes between two autosaves, 0 for the option of the game.
    pub interval: u32,
    /// Virtual key code of the quicksave key.
    pub quicksave: Option<u32>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            history: 5,
            months: 12,
            interval: 0,
            quicksave: Some(VK_F1 + 8),
        }
    }
}

fn number(value: &str, min: u32, max: u32) -> Option<u32> {
    value.parse().ok().filter(|n| (min..=max).contains(n))
}

fn key(value: &str) -> Option<Option<u32>> {
    if value.eq_ignore_ascii_case("off") {
        return Some(None);
    }
    let n = value.strip_prefix(['F', 'f'])?.parse().ok()?;
    FREE_KEYS.contains(&n).then(|| Some(VK_F1 + n - 1))
}

impl Config {
    /// Settings that are missing or make no sense keep their default.
    pub fn parse(text: &str) -> Self {
        let mut config = Self::default();
        for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
            if line.is_empty() || line.starts_with(['#', ';', '[']) {
                continue;
            }
            let (name, value) = line.split_once('=').map_or((line, ""), |(name, value)| (name.trim(), value.trim()));
            let known = match name {
                "history" => number(value, 1, 20).map(|n| config.history = n),
                "months" => number(value, 0, 120).map(|n| config.months = n as usize),
                "interval" => number(value, 0, 60).map(|n| config.interval = n),
                "quicksave" => key(value).map(|k| config.quicksave = k),
                _ => None,
            };
            if known.is_none() {
                warn!("Ignoring the setting {line:?}");
            }
        }
        config
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supplied_file_holds_the_defaults() {
        let text = include_str!("../autosave_history.ini");
        assert_eq!(Config::parse(text), Config::default());
        for name in ["history=", "months=", "interval=", "quicksave="] {
            assert_eq!(text.lines().filter(|line| line.starts_with(name)).count(), 1, "{name}");
        }
    }

    #[test]
    fn reads_all_settings() {
        let config = Config::parse("\u{feff}[autosave]\r\n history = 20\r\nmonths=0\r\ninterval=1\r\nquicksave=f11\r\n");
        assert_eq!(
            config,
            Config {
                history: 20,
                months: 0,
                interval: 1,
                quicksave: Some(0x7a)
            }
        );
        assert_eq!(Config::parse("quicksave=off").quicksave, None);
        assert_eq!(Config::default().quicksave, Some(0x78));
    }

    #[test]
    fn nonsense_keeps_the_defaults() {
        let text = "history=0\nhistory=21\nmonths=-1\ninterval=61\ninterval\nquicksave=F5\nquicksave=F12\nquicksave=F\nquicksave=Q\nother=1";
        assert_eq!(Config::parse(text), Config::default());
    }
}

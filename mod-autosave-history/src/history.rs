//! Savegames on the disk. A savegame is a pair of files, `.pat` and `.pst`.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

const TICKS_PER_DAY: u32 = 256;
const DAYS_PER_YEAR: u32 = 365;
const DAYS_OF_MONTHS: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

fn files(folder: &Path, name: &str) -> [PathBuf; 2] {
    ["pat", "pst"].map(|extension| folder.join(format!("{name}.{extension}")))
}

/// The older savegames of `name`. Number 1 is the youngest of them.
fn older(name: &str, number: u32) -> String {
    format!("{name}-{number}")
}

/// The game writes the `.pst` file last, and only if the `.pat` file is complete.
pub fn is_complete(folder: &Path, name: &str) -> bool {
    files(folder, name)
        .iter()
        .all(|file| fs::metadata(file).is_ok_and(|data| data.is_file() && data.len() > 0))
}

fn remove(folder: &Path, name: &str) -> io::Result<()> {
    for file in files(folder, name) {
        match fs::remove_file(file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// Moves both files or none.
fn rename(folder: &Path, from: &str, to: &str) -> io::Result<()> {
    let ([from_pat, from_pst], [to_pat, to_pst]) = (files(folder, from), files(folder, to));
    fs::rename(&from_pst, &to_pst)?;
    if let Err(e) = fs::rename(&from_pat, &to_pat) {
        let _ = fs::rename(&to_pst, &from_pst);
        return Err(e);
    }
    Ok(())
}

/// Before the game saves: moves the savegame `name` and the `keep` older ones up by one, so that
/// nothing is overwritten. Until [`finish`], there can be one more than `keep`.
pub fn make_room(folder: &Path, name: &str, keep: u32) -> io::Result<()> {
    if !is_complete(folder, name) {
        // Nothing there, or the rest of a crash. The game may overwrite it.
        return Ok(());
    }
    let free = (1..=keep).find(|&number| !is_complete(folder, &older(name, number))).unwrap_or(keep + 1);
    for number in (1..free).rev() {
        rename(folder, &older(name, number), &older(name, number + 1))?;
    }
    rename(folder, name, &older(name, 1))
}

/// After the game has saved. Removes the oldest savegame, or brings back the last one if the game
/// did not save, which it does not tell. Returns whether there is a new savegame.
pub fn finish(folder: &Path, name: &str, keep: u32) -> io::Result<bool> {
    if is_complete(folder, name) {
        remove(folder, &older(name, keep + 1))?;
        return Ok(true);
    }
    if is_complete(folder, &older(name, 1)) {
        remove(folder, name)?;
        rename(folder, &older(name, 1), name)?;
    }
    Ok(false)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Month {
    pub year: u32,
    /// 1 to 12.
    pub month: u32,
}

impl Month {
    /// From the time of the game. There are no leap years.
    pub fn from_ticks(ticks: u32) -> Self {
        let days = ticks / TICKS_PER_DAY;
        let mut day = days % DAYS_PER_YEAR;
        let mut month = 0;
        while day >= DAYS_OF_MONTHS[month] {
            day -= DAYS_OF_MONTHS[month];
            month += 1;
        }
        Self {
            year: days / DAYS_PER_YEAR,
            month: month as u32 + 1,
        }
    }

    fn savegame(&self, name: &str) -> String {
        format!("{name}-{:04}-{:02}", self.year, self.month)
    }
}

/// Is `file` a monthly savegame of `name`?
fn is_monthly(file: &str, name: &str) -> bool {
    let digits = |text: &str, length| text.len() == length && text.bytes().all(|c| c.is_ascii_digit());
    file.strip_prefix(name)
        .and_then(|rest| rest.strip_prefix('-'))
        .and_then(|rest| rest.split_once('-'))
        .is_some_and(|(year, month)| digits(year, 4) && digits(month, 2))
}

/// Remembers for which month there is a copy.
#[derive(Debug, Default)]
pub struct Monthly {
    last: Option<Month>,
}

impl Monthly {
    /// Copies the savegame `name` if it is the first one of this month, and removes the oldest copies.
    /// An older game that is loaded and played on gets new copies. After the start of the program,
    /// an existing copy stays: it is the better one, from the beginning of the month.
    pub fn update(&mut self, folder: &Path, name: &str, now: Month, keep: usize) -> io::Result<bool> {
        let copy = now.savegame(name);
        let due = match self.last {
            Some(last) => last != now,
            None => !is_complete(folder, &copy),
        };
        if due {
            let ([from_pat, from_pst], [to_pat, to_pst]) = (files(folder, name), files(folder, &copy));
            fs::copy(from_pst, to_pst)?;
            fs::copy(from_pat, to_pat)?;
        }
        self.last = Some(now);
        if due {
            remove_oldest(folder, name, keep)?;
        }
        Ok(due)
    }
}

/// By the time of saving, because a second game can play in other years.
fn remove_oldest(folder: &Path, name: &str, keep: usize) -> io::Result<()> {
    let mut copies: Vec<(SystemTime, String)> = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let Some(file) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("pat")) && is_monthly(file, name) {
            copies.push((fs::metadata(&path)?.modified()?, file.to_owned()));
        }
    }
    copies.sort();
    let surplus = copies.len().saturating_sub(keep);
    for (_, copy) in &copies[..surplus] {
        remove(folder, copy)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::BTreeMap,
        sync::atomic::{AtomicU32, Ordering},
        time::Duration,
    };

    /// The game leaves out savegames with a longer name in its list (`0x4344de`).
    const LONGEST_NAME: usize = 12;

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            static COUNT: AtomicU32 = AtomicU32::new(0);
            let number = COUNT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("autosave-history-{}-{number}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn write(&self, name: &str, content: &str) {
            for file in files(&self.0, name) {
                fs::write(file, content).unwrap();
            }
        }

        /// Name and content of all savegames. Both files have to belong together.
        fn saves(&self) -> BTreeMap<String, String> {
            let mut saves = BTreeMap::new();
            for entry in fs::read_dir(&self.0).unwrap() {
                let path = entry.unwrap().path();
                let name = path.file_stem().unwrap().to_str().unwrap().to_owned();
                let [pat, pst] = files(&self.0, &name).map(|file| fs::read_to_string(file).unwrap());
                assert_eq!(pat, pst, "{name}");
                saves.insert(name, pat);
            }
            saves
        }

        fn autosave(&self, content: &str, keep: u32) {
            make_room(&self.0, "AUTO", keep).unwrap();
            assert!(!files(&self.0, "AUTO").iter().any(|file| file.exists()));
            self.write("AUTO", content);
            assert!(finish(&self.0, "AUTO", keep).unwrap());
        }

        fn age(&self, name: &str, seconds: u64) {
            for file in files(&self.0, name) {
                let time = SystemTime::now() - Duration::from_secs(seconds);
                fs::File::options().write(true).open(file).unwrap().set_modified(time).unwrap();
            }
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn saves<const N: usize>(expected: [(&str, &str); N]) -> BTreeMap<String, String> {
        expected.map(|(name, content)| (name.to_owned(), content.to_owned())).into()
    }

    #[test]
    fn keeps_the_last_ones() {
        let folder = Folder::new();
        folder.write("test", "mine");
        for content in ["1", "2", "3", "4", "5"] {
            folder.autosave(content, 2);
        }
        assert_eq!(folder.saves(), saves([("AUTO", "5"), ("AUTO-1", "4"), ("AUTO-2", "3"), ("test", "mine")]));
    }

    #[test]
    fn a_history_of_one_is_the_original() {
        let folder = Folder::new();
        for content in ["1", "2", "3"] {
            folder.autosave(content, 0);
        }
        assert_eq!(folder.saves(), saves([("AUTO", "3")]));
    }

    #[test]
    fn a_gap_is_filled_first() {
        let folder = Folder::new();
        folder.write("AUTO", "4");
        folder.write("AUTO-1", "3");
        folder.write("AUTO-3", "1");
        folder.autosave("5", 4);
        assert_eq!(folder.saves(), saves([("AUTO", "5"), ("AUTO-1", "4"), ("AUTO-2", "3"), ("AUTO-3", "1")]));
    }

    #[test]
    fn nothing_is_lost_if_the_game_does_not_save() {
        let folder = Folder::new();
        for content in ["1", "2", "3"] {
            folder.autosave(content, 2);
        }
        for half_a_file in [false, true, true] {
            make_room(&folder.0, "AUTO", 2).unwrap();
            if half_a_file {
                fs::write(folder.0.join("AUTO.pat"), "broken").unwrap();
            }
            assert!(!finish(&folder.0, "AUTO", 2).unwrap());
            assert_eq!(folder.saves().into_values().collect::<Vec<_>>(), ["3", "2", "1"]);
        }
        folder.autosave("4", 2);
        assert_eq!(folder.saves(), saves([("AUTO", "4"), ("AUTO-1", "3"), ("AUTO-2", "2")]));
    }

    #[test]
    fn the_rest_of_a_crash_does_not_enter_the_history() {
        let folder = Folder::new();
        folder.write("AUTO-1", "2");
        folder.write("AUTO-2", "1");
        fs::write(folder.0.join("AUTO.pat"), "broken").unwrap();
        make_room(&folder.0, "AUTO", 2).unwrap();
        folder.write("AUTO", "3");
        assert!(finish(&folder.0, "AUTO", 2).unwrap());
        assert_eq!(folder.saves(), saves([("AUTO", "3"), ("AUTO-1", "2"), ("AUTO-2", "1")]));
    }

    #[test]
    fn a_locked_file_keeps_both_files_together() {
        use std::os::windows::fs::OpenOptionsExt;
        let folder = Folder::new();
        folder.autosave("1", 2);
        folder.autosave("2", 2);
        let lock = fs::File::options().read(true).share_mode(0).open(folder.0.join("AUTO-1.pat")).unwrap();
        assert!(make_room(&folder.0, "AUTO", 2).is_err());
        drop(lock);
        assert_eq!(folder.saves(), saves([("AUTO", "2"), ("AUTO-1", "1")]));
    }

    #[test]
    fn months_follow_the_calendar_of_the_game() {
        let month = |year, month| Month { year, month };
        let ticks = |year: u32, day: u32| (year * 365 + day) * 256;
        assert_eq!(Month::from_ticks(ticks(1414, 0)), month(1414, 1));
        assert_eq!(Month::from_ticks(ticks(1414, 31) - 1), month(1414, 1));
        assert_eq!(Month::from_ticks(ticks(1414, 31)), month(1414, 2));
        assert_eq!(Month::from_ticks(ticks(1414, 59)), month(1414, 3));
        assert_eq!(Month::from_ticks(ticks(1415, 0) - 1), month(1414, 12));
        assert!(Month::from_ticks(u32::MAX).month <= 12);
    }

    #[test]
    fn names_fit_into_the_list_of_the_game() {
        let month = Month { year: 1414, month: 9 }.savegame("AUTO");
        assert_eq!(month, "AUTO-1414-09");
        assert!(month.len() <= LONGEST_NAME && older("QUICK", 21).len() <= LONGEST_NAME);
        assert!(is_monthly(&month, "AUTO"));
        for other in [
            "AUTO",
            "AUTO-1",
            "AUTO-1414",
            "AUTO-1414-9",
            "AUTO-1414-0x",
            "auto-1414-09",
            "QUICK-1",
            "MyAUTO-1414-09",
        ] {
            assert!(!is_monthly(other, "AUTO"), "{other}");
        }
    }

    #[test]
    fn one_copy_per_month() {
        let folder = Folder::new();
        let month = |month| Month { year: 1414, month };
        let mut monthly = Monthly::default();
        folder.write("AUTO", "sep a");
        assert!(monthly.update(&folder.0, "AUTO", month(9), 12).unwrap());
        folder.write("AUTO", "sep b");
        assert!(!monthly.update(&folder.0, "AUTO", month(9), 12).unwrap());
        folder.write("AUTO", "oct");
        assert!(monthly.update(&folder.0, "AUTO", month(10), 12).unwrap());
        assert_eq!(folder.saves(), saves([("AUTO", "oct"), ("AUTO-1414-09", "sep a"), ("AUTO-1414-10", "oct")]));

        // The game is started again in the same month.
        let mut monthly = Monthly::default();
        folder.write("AUTO", "oct later");
        assert!(!monthly.update(&folder.0, "AUTO", month(10), 12).unwrap());
        // An older savegame is loaded.
        folder.write("AUTO", "sep again");
        assert!(monthly.update(&folder.0, "AUTO", month(9), 12).unwrap());
        assert_eq!(folder.saves()["AUTO-1414-09"], "sep again");
        assert_eq!(folder.saves()["AUTO-1414-10"], "oct");
    }

    #[test]
    fn only_the_oldest_copies_are_removed() {
        let folder = Folder::new();
        for (name, age) in [("AUTO-1414-07", 30), ("AUTO-1414-08", 20), ("AUTO-1400-01", 10), ("AUTO-1", 99), ("mine", 99)] {
            folder.write(name, name);
            folder.age(name, age);
        }
        folder.write("AUTO", "new");
        Monthly::default().update(&folder.0, "AUTO", Month { year: 1400, month: 2 }, 3).unwrap();
        let names: Vec<_> = folder.saves().into_keys().collect();
        assert_eq!(names, ["AUTO", "AUTO-1", "AUTO-1400-01", "AUTO-1400-02", "AUTO-1414-08", "mine"]);
    }
}

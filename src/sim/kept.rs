//! Lands that have been made before, kept on the disk: their coarse grid with rain, rivers and ways, and what grows
//! where. The fine heights follow from the grid and are worked out as always. So a land from the disk is the same as a
//! new one, and its file is small; all heights of the largest maps would take a gigabyte.
//!
//! What cannot be read or written is not missed: the land is then made anew.

use super::maps::Choice;
use bevy::math::Vec2;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

/// Everything that decides what a land looks like. After a change in any of it, no file from before fits any more.
const MAKERS: [&str; 6] = [
    include_str!("relief.rs"),
    include_str!("terrain.rs"),
    include_str!("earth.rs"),
    include_str!("maps.rs"),
    include_str!("places.rs"),
    include_str!("city.rs"),
];
/// Lands that are kept; one takes 100 MB at most.
const MOST: usize = 8;
/// What is made faster than this is not worth a file.
const WORTH: Duration = Duration::from_secs(1);
const ENDING: &str = "land";
const HOUR: Duration = Duration::from_secs(3600);

/// A place for one land.
pub struct Kept {
    file: PathBuf,
    /// Tells this land from all others.
    key: u64,
    /// Time a land has to take to be kept.
    worth: Duration,
}

impl Kept {
    /// The place in the folder where the system wants such things to be.
    pub fn new(choice: &Choice, seed: u32, bases: &[Vec2]) -> Option<Self> {
        let folder = |name: &str| std::env::var_os(name).map(PathBuf::from);
        let folder = folder("LOCALAPPDATA")
            .or_else(|| folder("XDG_CACHE_HOME"))
            .or_else(|| Some(folder("HOME")?.join(".cache")))?;
        // Tests leave nothing behind.
        (!cfg!(test)).then(|| Self::at(&folder.join("lso_bevy/lands"), choice, seed, bases))
    }

    fn at(folder: &Path, choice: &Choice, seed: u32, bases: &[Vec2]) -> Self {
        static MADE_BY: OnceLock<u64> = OnceLock::new();
        let makers = MADE_BY.get_or_init(|| {
            let all = MAKERS.iter().flat_map(|m| m.bytes());
            all.fold(START, |sum, byte| mix(sum, u64::from(byte)))
        });
        let mut key = mix(*makers, u64::from(seed));
        for byte in format!("{choice:?}").bytes() {
            key = mix(key, u64::from(byte));
        }
        for base in bases {
            let [x, y] = base.to_array().map(f32::to_bits);
            key = mix(key, u64::from(x) << 32 | u64::from(y));
        }
        Self {
            file: folder.join(format!("{key:016x}.{ENDING}")),
            key,
            worth: WORTH,
        }
    }

    /// The parts of the land, if there is a file and nothing is wrong with it.
    pub fn read<const N: usize>(&self) -> Option<[Vec<u8>; N]> {
        let bytes = fs::read(&self.file).ok()?;
        let (head, mut rest) = bytes.split_first_chunk::<8>()?;
        if u64::from_le_bytes(*head) != sum(self.key, rest) {
            return None;
        }
        let mut parts = [const { Vec::new() }; N];
        for part in &mut parts {
            let (length, others) = rest.split_first_chunk::<8>()?;
            let length = u64::from_le_bytes(*length) as usize;
            let (own, others) = others.split_at_checked(length)?;
            (*part, rest) = (own.to_vec(), others);
        }
        // It has been of use, so others have to go first.
        let file = fs::File::options().append(true).open(&self.file);
        file.and_then(|f| f.set_modified(SystemTime::now())).ok();
        Some(parts)
    }

    /// Keeps these parts of the land, if it took long enough to make them.
    pub fn write(&self, parts: &[&[u8]], took: Duration) {
        if took >= self.worth {
            self.keep(parts).ok();
        }
    }

    fn keep(&self, parts: &[&[u8]]) -> std::io::Result<()> {
        let mut bytes = vec![0; 8];
        for part in parts {
            bytes.extend((part.len() as u64).to_le_bytes());
            bytes.extend_from_slice(part);
        }
        let sum = sum(self.key, &bytes[8..]);
        bytes[..8].copy_from_slice(&sum.to_le_bytes());
        let folder = self.file.parent().expect("a folder");
        fs::create_dir_all(folder)?;
        // Nobody ever finds half a file, also if two games write the same one.
        let half = self.file.with_extension(std::process::id().to_string());
        let written = fs::write(&half, bytes).and_then(|()| fs::rename(&half, &self.file));
        if written.is_err() {
            fs::remove_file(&half).ok();
        }
        written?;
        clear(folder)
    }
}

/// Takes away the lands nobody has played on for the longest time, and what a game left behind that ended while it wrote.
fn clear(folder: &Path) -> std::io::Result<()> {
    let files = fs::read_dir(folder)?.filter_map(|entry| {
        let entry = entry.ok()?;
        Some((entry.metadata().ok()?.modified().ok()?, entry.path()))
    });
    let (mut lands, halves): (Vec<_>, Vec<_>) =
        files.partition(|(_, file)| file.extension().is_some_and(|e| e == ENDING));
    lands.sort();
    lands.truncate(lands.len().saturating_sub(MOST));
    let old = |when: &SystemTime| when.elapsed().is_ok_and(|e| e > HOUR);
    let halves = halves.into_iter().filter(|(when, _)| old(when));
    lands
        .into_iter()
        .chain(halves)
        .try_for_each(|(_, file)| fs::remove_file(file))
}

const START: u64 = 0xcbf2_9ce4_8422_2325;

fn mix(sum: u64, more: u64) -> u64 {
    (sum ^ more)
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        .rotate_left(29)
}

fn sum(key: u64, bytes: &[u8]) -> u64 {
    let (whole, rest) = bytes.as_chunks::<8>();
    let sum = whole
        .iter()
        .fold(key, |sum, b| mix(sum, u64::from_le_bytes(*b)));
    rest.iter().fold(sum, |sum, b| mix(sum, u64::from(*b)))
}

#[cfg(test)]
mod tests {
    use super::super::relief;
    use super::*;

    /// An empty folder that is gone after the test.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("lso_bevy_{name}_{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        fn lands(&self) -> usize {
            fs::read_dir(&self.0).unwrap().count()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).ok();
        }
    }

    /// Whatever is wrong with a file, it is only not used.
    #[test]
    fn only_whole_files_of_the_same_land_are_read() {
        let folder = Folder::new("whole");
        let (choice, bases) = (Choice::default(), [Vec2::splat(700.0)]);
        let kept = Kept::at(&folder.0, &choice, 7, &bases);
        assert!(kept.read::<2>().is_none());
        kept.write(&[&[1, 2, 3], &[]], Duration::ZERO);
        assert_eq!(folder.lands(), 0, "not worth it");
        kept.write(&[&[1, 2, 3], &[]], WORTH);
        assert_eq!(kept.read::<2>(), Some([vec![1, 2, 3], vec![]]));
        assert!(kept.read::<3>().is_none(), "another number of parts");
        let others = [
            Kept::at(&folder.0, &choice, 8, &bases),
            Kept::at(&folder.0, &choice, 7, &[Vec2::splat(701.0)]),
            Kept::at(&folder.0, &Choice { size: 8, ..choice }, 7, &bases),
        ];
        for other in others {
            assert!(other.read::<2>().is_none());
            // Not even under the wrong name.
            fs::copy(&kept.file, &other.file).unwrap();
            assert!(other.read::<2>().is_none());
        }
        let mut bytes = fs::read(&kept.file).unwrap();
        bytes[17] ^= 1;
        fs::write(&kept.file, &bytes).unwrap();
        assert!(kept.read::<2>().is_none(), "a wrong number");
        fs::write(&kept.file, &bytes[..9]).unwrap();
        assert!(kept.read::<2>().is_none(), "cut off");
    }

    #[test]
    fn the_oldest_lands_go_first() {
        let folder = Folder::new("oldest");
        let choice = Choice::default();
        let land = |seed: usize| Kept::at(&folder.0, &choice, seed as u32, &[]);
        let long_ago = SystemTime::now() - Duration::from_secs(100_000);
        for seed in 0..MOST {
            land(seed).write(&[&[1]], WORTH);
            let file = fs::File::options().append(true).open(land(seed).file);
            let when = long_ago + Duration::from_secs(seed as u64);
            file.unwrap().set_modified(when).unwrap();
        }
        // The first one is used again, so the second is the oldest now.
        assert!(land(0).read::<1>().is_some());
        land(MOST).write(&[&[1]], WORTH);
        assert_eq!(folder.lands(), MOST);
        assert!(land(0).read::<1>().is_some());
        assert!(land(1).read::<1>().is_none());
        assert!(land(MOST).read::<1>().is_some());
        // Half a file is left alone while somebody may be at it.
        let halves = ["old.123", "new.456"].map(|name| folder.0.join(name));
        for half in &halves {
            fs::write(half, [1]).unwrap();
        }
        let file = fs::File::options().append(true).open(&halves[0]);
        file.unwrap().set_modified(long_ago).unwrap();
        land(MOST).write(&[&[1]], WORTH);
        assert_eq!(halves.map(|half| half.exists()), [false, true]);
    }

    /// The second time the land comes from the disk, and every height and every wood is the same.
    #[test]
    fn a_kept_land_is_the_same_as_a_new_one() {
        let folder = Folder::new("same");
        for name in ["random", "emerald fjords"] {
            let choice = Choice::named(name, Some(4)).unwrap();
            let bases = &choice.seats(5)[..2];
            let mut kept = Kept::at(&folder.0, &choice, 5, bases);
            kept.worth = Duration::ZERO;
            let new = relief::make(&choice, 5, bases, None);
            let before = folder.lands();
            let first = relief::make(&choice, 5, bases, Some(&kept));
            assert_eq!(folder.lands(), before + 1);
            let again = relief::make(&choice, 5, bases, Some(&kept));
            for land in [first, again] {
                let steps = new.steps;
                for y in 0..=steps.y {
                    for x in 0..=steps.x {
                        let (a, b) = (new.at_step(x, y), land.at_step(x, y));
                        assert_eq!(a.to_bits(), b.to_bits(), "{name} at {x}, {y}");
                    }
                }
                assert!(new.cover.forest == land.cover.forest);
                assert!(new.cover.clime == land.cover.clime);
            }
        }
    }
}

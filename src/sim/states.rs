//! The 64 states of the world, by economy, people and area: where each has its base on the map of the Earth, how great a
//! power it is and with whom it goes. `earth` takes its places from here.

use super::units::Good;

/// How great a power a state is. It decides what it begins with and what it earns.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Tier {
    Small,
    Middle,
    Great,
}

/// What a state of a tier begins with.
pub struct Start {
    pub money: f64,
    pub people: f64,
    /// Units of its first army, and the most it can have at once.
    pub army: usize,
    pub limit: u32,
    /// How many times the usual income it has.
    pub wealth: f32,
}

impl Tier {
    pub fn name(self) -> &'static str {
        ["small power", "middle power", "great power"][self as usize]
    }

    pub fn start(self) -> Start {
        match self {
            Tier::Great => Start {
                money: 2500.0,
                people: 200.0,
                army: 120,
                limit: 800,
                wealth: 1.6,
            },
            Tier::Middle => Start {
                money: 1200.0,
                people: 120.0,
                army: 80,
                limit: 550,
                wealth: 1.0,
            },
            Tier::Small => Start {
                money: 700.0,
                people: 80.0,
                army: 45,
                limit: 380,
                wealth: 0.75,
            },
        }
    }
}

/// With whom a state goes from the beginning. It only colours what they think of each other.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bloc {
    West,
    East,
    Neither,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct State {
    pub name: &'static str,
    /// Degrees of longitude and latitude.
    pub lon: f32,
    pub lat: f32,
    /// Those with the same number can walk to each other.
    pub land: u8,
    pub tier: Tier,
    pub bloc: Bloc,
}

pub const AMERICA: u8 = 0;
pub const OLD_WORLD: u8 = 1;
/// From here on every state has an island, or all of a continent, for itself.
pub const ALONE: u8 = 2;

const fn state(name: &'static str, lon: f32, lat: f32, land: u8, tier: Tier, bloc: Bloc) -> State {
    State {
        name,
        lon,
        lat,
        land,
        tier,
        bloc,
    }
}

/// The first eight are the seats of up to eight players, in their order. The more play, the more of the list is used, so
/// that those who play are never close together on a small map.
#[rustfmt::skip]
pub const ALL: [State; 64] = {
    use Bloc::*;
    use Tier::*;
    [
        state("United States", -97.0, 39.5, AMERICA, Great, West),
        state("Brazil", -53.0, -12.0, AMERICA, Middle, Neither),
        state("Germany", 9.5, 50.5, OLD_WORLD, Great, West),
        state("Nigeria", 8.0, 9.5, OLD_WORLD, Middle, Neither),
        state("Russia", 38.0, 53.5, OLD_WORLD, Great, East),
        state("China", 113.5, 33.2, OLD_WORLD, Great, East),
        state("India", 78.5, 21.5, OLD_WORLD, Great, Neither),
        state("Australia", 143.5, -29.0, ALONE, Middle, West),

        state("Argentina", -63.0, -33.0, AMERICA, Middle, Neither),
        state("Egypt", 29.5, 26.5, OLD_WORLD, Middle, Neither),
        state("Kazakhstan", 68.0, 48.0, OLD_WORLD, Small, East),
        state("Canada", -106.0, 53.0, AMERICA, Middle, West),
        state("South Africa", 25.0, -28.0, OLD_WORLD, Middle, Neither),
        state("Iran", 55.0, 33.0, OLD_WORLD, Middle, East),
        state("Japan", 138.4, 36.0, ALONE + 1, Great, West),
        state("Indonesia", 110.3, -7.4, ALONE + 2, Middle, Neither),

        state("Mexico", -102.0, 22.0, AMERICA, Middle, West),
        state("Peru", -75.0, -9.5, AMERICA, Small, Neither),
        state("Spain", -3.6, 40.0, OLD_WORLD, Middle, West),
        state("Algeria", 3.5, 31.5, OLD_WORLD, Middle, East),
        state("Turkey", 33.5, 39.2, OLD_WORLD, Middle, West),
        state("Vietnam", 105.0, 21.4, OLD_WORLD, Middle, Neither),
        state("United Kingdom", -1.4, 52.4, ALONE + 3, Great, West),
        state("Ethiopia", 40.0, 8.0, OLD_WORLD, Middle, Neither),
        state("Sweden", 15.0, 61.5, OLD_WORLD, Middle, West),
        state("Angola", 17.0, -12.0, OLD_WORLD, Small, Neither),
        state("Saudi Arabia", 45.0, 23.5, OLD_WORLD, Middle, Neither),
        state("Colombia", -73.0, 5.0, AMERICA, Small, West),
        state("Pakistan", 68.5, 29.0, OLD_WORLD, Middle, East),
        state("Ukraine", 31.0, 49.0, OLD_WORLD, Middle, West),
        state("Philippines", 121.2, 16.8, ALONE + 4, Small, West),
        state("New Zealand", 175.8, -38.6, ALONE + 5, Small, West),

        state("France", 2.4, 46.6, OLD_WORLD, Great, West),
        state("Italy", 12.2, 43.3, OLD_WORLD, Middle, West),
        state("Chile", -70.4, -32.6, AMERICA, Small, Neither),
        state("Venezuela", -65.5, 7.8, AMERICA, Small, East),
        state("Morocco", -6.0, 32.5, OLD_WORLD, Small, West),
        state("Kenya", 37.4, 0.4, OLD_WORLD, Small, Neither),
        state("Sudan", 31.0, 15.0, OLD_WORLD, Small, Neither),
        state("Thailand", 101.6, 15.6, OLD_WORLD, Middle, Neither),
        state("Myanmar", 96.0, 21.2, OLD_WORLD, Small, East),
        state("Bangladesh", 89.6, 24.8, OLD_WORLD, Small, Neither),
        state("Uzbekistan", 64.0, 41.0, OLD_WORLD, Small, Neither),
        state("Iraq", 43.4, 33.0, OLD_WORLD, Small, Neither),
        state("South Korea", 128.0, 36.2, OLD_WORLD, Middle, West),
        state("Poland", 19.8, 52.2, OLD_WORLD, Middle, West),
        state("Romania", 25.0, 45.6, OLD_WORLD, Small, West),
        state("Finland", 27.0, 63.5, OLD_WORLD, Small, West),

        state("Norway", 8.6, 61.0, OLD_WORLD, Small, West),
        state("Netherlands", 5.4, 52.0, OLD_WORLD, Middle, West),
        state("Switzerland", 7.4, 46.8, OLD_WORLD, Small, Neither),
        state("Austria", 14.6, 47.6, OLD_WORLD, Small, Neither),
        state("Portugal", -7.8, 39.6, OLD_WORLD, Small, West),
        state("Greece", 21.9, 39.6, OLD_WORLD, Small, West),
        state("Belarus", 28.2, 53.6, OLD_WORLD, Small, East),
        state("North Korea", 126.8, 40.2, OLD_WORLD, Middle, East),
        state("Israel", 35.4, 31.6, OLD_WORLD, Middle, West),
        state("Emirates", 54.0, 23.0, OLD_WORLD, Small, West),
        state("Afghanistan", 65.6, 34.4, OLD_WORLD, Small, Neither),
        state("Malaysia", 102.2, 4.0, OLD_WORLD, Small, Neither),
        state("Taiwan", 120.9, 23.8, ALONE + 6, Small, West),
        state("DR Congo", 22.0, -3.0, OLD_WORLD, Small, Neither),
        state("Tanzania", 35.0, -6.6, OLD_WORLD, Small, Neither),
        state("Cuba", -78.6, 21.7, ALONE + 7, Small, East),
    ]
};

/// Those who do not like each other from the beginning, whatever else there is between them.
#[rustfmt::skip]
const RIVALS: &[(&str, &str)] = &[
    ("United States", "Russia"), ("United States", "China"), ("United States", "Cuba"), ("United States", "Iran"),
    ("Russia", "Ukraine"), ("Russia", "Poland"), ("China", "Taiwan"), ("China", "India"), ("China", "Japan"),
    ("India", "Pakistan"), ("South Korea", "North Korea"), ("Iran", "Israel"), ("Iran", "Saudi Arabia"),
    ("Iran", "Iraq"), ("Greece", "Turkey"), ("Egypt", "Ethiopia"), ("Algeria", "Morocco"), ("Sudan", "Ethiopia"),
    ("Colombia", "Venezuela"), ("Chile", "Peru"), ("China", "Vietnam"), ("Pakistan", "Afghanistan"),
];

/// Those whose chips and whose oil the others buy; everybody else is known for steel.
const CHIPS: [&str; 16] = [
    "United States", "Japan", "Germany", "South Korea", "Taiwan", "Netherlands", "China", "Israel", "Malaysia",
    "Switzerland", "Sweden", "Finland", "United Kingdom", "Philippines", "Mexico", "Vietnam",
];
const OIL: [&str; 16] = [
    "Russia", "Saudi Arabia", "Iran", "Iraq", "Emirates", "Norway", "Venezuela", "Nigeria", "Algeria", "Kazakhstan",
    "Angola", "Canada", "Colombia", "Indonesia", "Egypt", "Uzbekistan",
];

impl State {
    /// What it makes more of than it needs, when the machine plays it.
    pub fn sells(&self) -> Good {
        match self.name {
            name if CHIPS.contains(&name) => Good::Chips,
            name if OIL.contains(&name) => Good::Oil,
            _ => Good::Steel,
        }
    }
}

pub fn are_rivals(a: &str, b: &str) -> bool {
    RIVALS.contains(&(a, b)) || RIVALS.contains(&(b, a))
}

/// The state that is called like this, whatever its letters; its beginning is enough, if no other begins the same.
pub fn find(name: &str) -> Option<&'static State> {
    let name = name.trim().to_lowercase();
    let name = match name.as_str() {
        "usa" | "us" | "america" => "united states",
        "uk" | "britain" | "england" => "united kingdom",
        "uae" => "emirates",
        "congo" | "drc" => "dr congo",
        name => name,
    };
    let is = |s: &&State| s.name.to_lowercase() == name;
    ALL.iter().find(is).or_else(|| {
        let mut like = ALL
            .iter()
            .filter(|s| !name.is_empty() && s.name.to_lowercase().starts_with(name));
        like.next().filter(|_| like.next().is_none())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_are_found_by_name() {
        let name = |s: &str| find(s).map(|s| s.name);
        assert_eq!(name("japan"), Some("Japan"));
        assert_eq!(name("USA"), Some("United States"));
        assert_eq!(name("south k"), Some("South Korea"));
        assert_eq!(name("united"), None);
        assert_eq!(name("atlantis"), None);
        assert!(are_rivals("Pakistan", "India") && !are_rivals("France", "India"));
        for (a, b) in RIVALS {
            assert!(find(a).is_some() && find(b).is_some(), "{a}, {b}");
        }
        let great = ALL.iter().filter(|s| s.tier == Tier::Great).count();
        assert_eq!(great, 8);
        let mut names: Vec<&str> = ALL.iter().map(|s| s.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 64);
    }
}

//! What makes one opponent different from another: how good it is, and what it likes.

use super::super::outcome::{Character, Level};

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Traits {
    pub level: Level,
    pub character: Character,
    /// Ticks between two rounds of thought.
    pub every: u32,
    /// Workers it wants at most.
    pub workers: u32,
    /// Building sites it has open at once.
    pub sites: usize,
    /// Share of what it spends that goes into units that fight, early and late.
    pub army: [f32; 2],
    /// How much stronger than the enemy it wants to be before it attacks.
    pub nerve: f32,
    /// Looks at what the enemy has before it chooses what to build.
    pub answers: bool,
    /// Sells what it has too much of.
    pub trades: bool,
    /// Seconds from which on it sends rockets, if ever.
    pub rockets: Option<f32>,
    /// Aircraft it wants for each hundred of money it earns a minute, times 100.
    pub wings: f32,
    /// How much it likes to dig in.
    pub walls: f32,
    /// Bands that lie in wait for the goods of the enemy at once, and groups that guard its own.
    pub raids: usize,
    pub watches: usize,
}

impl Traits {
    pub fn of(level: Level, character: Character) -> Self {
        let mut t = match level {
            Level::Easy => Self {
                level,
                character,
                every: 80,
                workers: 60,
                sites: 1,
                army: [0.4, 0.6],
                nerve: 2.0,
                answers: false,
                trades: false,
                rockets: None,
                wings: 0.5,
                walls: 0.5,
                raids: 0,
                watches: 0,
            },
            Level::Medium => Self {
                level,
                character,
                every: 40,
                workers: 160,
                sites: 2,
                army: [0.35, 0.7],
                nerve: 1.6,
                answers: true,
                trades: true,
                rockets: Some(900.0),
                wings: 1.0,
                walls: 1.0,
                raids: 1,
                watches: 1,
            },
            Level::Hard | Level::Brutal => Self {
                level,
                character,
                every: 20,
                workers: 260,
                sites: 4,
                army: [0.3, 0.75],
                nerve: 1.35,
                answers: true,
                trades: true,
                rockets: Some(600.0),
                wings: 1.0,
                walls: 1.0,
                raids: 2,
                watches: 2,
            },
        };
        match character {
            Character::Raider => {
                t.army[0] += 0.2;
                t.nerve *= 0.8;
                t.walls *= 0.4;
                t.raids += 1;
            }
            Character::Warden => {
                t.nerve *= 1.5;
                t.walls *= 2.5;
                t.raids = t.raids.saturating_sub(1);
                t.watches += 1;
                t.rockets = t.rockets.map(|r| r * 0.7);
            }
            Character::Airman => t.wings *= 3.0,
            Character::General | Character::Old => {}
        }
        t
    }
}

//! Who is still in the match (`Surrender.cs`): a side without buildings is out, and who gives up loses all he has.

use super::Owners;
use super::maps::Choice;
use super::{Building, Health, OWNERS, Relations, Unit};
use crate::nav::Nav;
use bevy::math::Vec2;
use bevy::prelude::*;

#[derive(Resource, Clone, Copy, Default, Debug)]
pub struct Outcome {
    /// Somebody can win; not so in battles that only show armies.
    pub counts: bool,
    /// Bits of the owners that have ever had a building or a unit, and of those that are out.
    pub played: Owners,
    pub out: Owners,
    /// Owners that have given up and whose things still have to go.
    leaving: Owners,
    /// Owners that have had a building.
    based: Owners,
    /// Owners who have won, once nobody is left to fight.
    pub winners: Owners,
}

impl Outcome {
    pub fn surrender(&mut self, owner: u8) {
        self.leaving |= 1 << owner & !self.out;
        self.out |= 1 << owner;
    }

    pub fn is_out(&self, owner: u8) -> bool {
        self.out >> owner & 1 != 0
    }

    /// It takes part and has not lost yet.
    pub fn is_in(&self, owner: u8) -> bool {
        let there = !self.counts || self.played >> owner & 1 != 0;
        there && !self.is_out(owner)
    }
}

/// Units and buildings that blow up in a tick when their owner gives up.
const UNITS: usize = 128;
const BUILDINGS: usize = 2;

pub fn judge(
    nav: Res<Nav>,
    relations: Res<Relations>,
    mut outcome: ResMut<Outcome>,
    mut units: Query<(&Unit, &mut Health), Without<Building>>,
    mut buildings: Query<(&Building, &mut Health), Without<Unit>>,
) {
    if outcome.leaving != 0 {
        let gone = |owner: u8| outcome.leaving >> owner & 1 != 0;
        let end = |health: &mut Health| health.0 = 0;
        let mut left = 0;
        let mine = units.iter_mut().filter(|(u, _)| gone(u.owner));
        for (i, (_, mut health)) in mine.enumerate() {
            left += 1;
            if i < UNITS {
                end(&mut health);
            }
        }
        let mine = buildings.iter_mut().filter(|(b, _)| gone(b.owner));
        for (i, (_, mut health)) in mine.enumerate() {
            left += 1;
            if i < BUILDINGS {
                end(&mut health);
            }
        }
        if left == 0 {
            outcome.leaving = 0;
        }
    }
    if !outcome.counts || !nav.tick.is_multiple_of(20) {
        return;
    }
    let mut housed = 0;
    let standing = buildings.iter().filter(|(b, _)| !b.kind.is_wall());
    standing.for_each(|(b, _)| housed |= 1 << b.owner);
    let mut there = housed;
    if there | outcome.out != outcome.played {
        units.iter().for_each(|(u, _)| there |= 1 << u.owner);
    }
    let homeless = outcome.played & !outcome.out & !housed;
    outcome.played |= there;
    for owner in (0..OWNERS as u8).filter(|o| homeless >> o & 1 != 0) {
        // Armies that never had a base fight on to the last man.
        if there >> owner & 1 == 0 || outcome.based >> owner & 1 != 0 {
            outcome.surrender(owner);
        }
    }
    outcome.based |= housed;
    let left = outcome.played & !outcome.out;
    // Only allies win together; as long as others are left who only keep peace, it goes on.
    let others = |owner: u8| left & !relations.friends[owner as usize] != 0;
    let fight = (0..OWNERS as u8).any(|o| left >> o & 1 != 0 && others(o));
    if !fight && outcome.winners == 0 && outcome.played.count_ones() > 1 {
        outcome.winners = left;
    }
}

/// A side of the match before it begins.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Seat {
    #[default]
    Empty,
    Player,
    Machine(Level),
}

#[derive(Clone, Copy, PartialEq, PartialOrd, Debug, Default)]
pub enum Level {
    Easy,
    #[default]
    Medium,
    Hard,
    Brutal,
}

impl Level {
    pub const ALL: [Self; 4] = [Self::Easy, Self::Medium, Self::Hard, Self::Brutal];
}

/// What kind of opponent a machine is. How good it is at that is its `Level`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Character {
    /// A bit of everything.
    #[default]
    General,
    /// Comes early and never stops.
    Raider,
    /// Bunkers, guns and rockets; comes late, but with all it has.
    Warden,
    /// Puts its money into aircraft.
    Airman,
    /// The simple one there was before.
    Old,
}

impl Character {
    pub const ALL: [Self; 5] = [
        Self::General,
        Self::Raider,
        Self::Warden,
        Self::Airman,
        Self::Old,
    ];

    pub fn name(self) -> &'static str {
        ["General", "Raider", "Warden", "Airman", "Old"][self as usize]
    }
}

/// What a match is to be like.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Setup {
    pub seats: [Seat; OWNERS],
    /// Only of those that the machine plays.
    pub characters: [Character; OWNERS],
    /// Owners with the same number above 0 are allies.
    pub teams: [u8; OWNERS],
    /// At which of the places of the map each owner begins.
    pub places: [u8; OWNERS],
    pub map: Choice,
    pub seed: u32,
    pub money: f32,
    /// How many times the income of the C# version.
    pub pace: f32,
}

impl Default for Setup {
    fn default() -> Self {
        let mut seats = [Seat::Empty; OWNERS];
        seats[0] = Seat::Player;
        seats[1] = Seat::Machine(Level::Medium);
        Self {
            seats,
            characters: [Character::default(); OWNERS],
            teams: [0; OWNERS],
            places: std::array::from_fn(|i| i as u8),
            map: Choice::default(),
            seed: 7,
            money: 300.0,
            pace: 4.0,
        }
    }
}

impl Setup {
    pub fn relations(&self) -> Relations {
        let mut relations = Relations::default();
        for a in 0..OWNERS {
            for b in 0..OWNERS {
                if self.teams[a] > 0 && self.teams[a] == self.teams[b] {
                    relations.friends[a] |= 1 << b;
                }
            }
        }
        relations
    }

    pub fn owners(&self) -> impl Iterator<Item = usize> {
        (0..OWNERS).filter(|o| self.plays(*o))
    }

    pub fn plays(&self, owner: usize) -> bool {
        self.seats[owner] != Seat::Empty
    }

    /// The base of this owner, who has to have a place on the map (`fit`).
    pub fn home(&self, owner: usize) -> Vec2 {
        self.map.seats(self.seed)[usize::from(self.places[owner])]
    }

    /// The places where somebody begins, in the order of the map and not of the owners: who swaps with whom must not
    /// change the land.
    pub fn bases(&self) -> Vec<Vec2> {
        let seats = self.map.seats(self.seed);
        let taken = |place: &usize| self.owner_at(*place).is_some();
        (0..seats.len()).filter(taken).map(|i| seats[i]).collect()
    }

    /// Who begins at this place.
    pub fn owner_at(&self, place: usize) -> Option<usize> {
        self.owners()
            .find(|o| usize::from(self.places[*o]) == place)
    }

    /// Lets an owner begin at this place, and whoever had it at his.
    pub fn take(&mut self, owner: usize, place: usize) {
        if !self.plays(owner) || place >= self.map.most_players() {
            return;
        }
        let old = self.places[owner];
        if let Some(other) = self.places.iter().position(|p| usize::from(*p) == place) {
            self.places[other] = old;
        }
        self.places[owner] = place as u8;
    }

    /// Takes away the players for whom the map has no room.
    pub fn fit(&mut self) {
        let most = self.map.most_players();
        self.seats[most..].fill(Seat::Empty);
        if self.places[..most].iter().any(|p| usize::from(*p) >= most) {
            self.places = Self::default().places;
        }
    }

    /// Somebody plays, and not everybody is on the same side.
    pub fn can_start(&self) -> bool {
        let all = self.owners().fold(0 as Owners, |bits, o| bits | 1 << o);
        let relations = self.relations();
        self.owners().any(|o| relations.enemies(o as u8) & all != 0)
    }
}

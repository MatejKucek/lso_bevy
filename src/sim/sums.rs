//! Sums over the exact state of a match, one for each part of it. Two machines that play the same match have the same
//! sums after every tick; where the first one differs tells when they went apart, and in what.
//!
//! Every bit counts: two numbers that would be printed alike are still different ones. What holds nothing that is not
//! also elsewhere is left out (`left_out`), and so are the numbers of routes, which mean nothing.

use super::*;
use bevy::ecs::entity::EntityHashSet;
use rayon::prelude::*;
use serde::ser::{self, Serialize, Serializer};
use std::fmt::Display;

/// Ticks between two looks at a part that is too large for every tick: 5 s. The large parts take turns.
pub const EVERY: u32 = 100;

/// Takes in all that belongs to one part.
enum Sink {
    Sum(Sum),
    /// The same to read, a line for each unit, building and resource.
    Text(String),
}

impl Sink {
    fn take(&mut self, what: &str, value: &impl Serialize) {
        match self {
            Sink::Sum(sum) => value.serialize(sum).expect("no part has a map"),
            Sink::Text(text) => {
                let value = ron::to_string(value).unwrap_or_else(|e| e.to_string());
                text.push_str(&format!("{what} {value}\n"));
            }
        }
    }

    /// All things that have these components, in the order in which the systems go through them.
    fn rows<'w, D: bevy::ecs::query::ReadOnlyQueryData>(&mut self, world: &'w World, what: &str)
    where
        for<'a, 's> D::Item<'a, 's>: Serialize,
    {
        // Nobody has ever had one of them.
        let Some(mut rows) = world.try_query::<D>() else {
            return;
        };
        let mut count = 0u64;
        for row in rows.iter(world) {
            self.take(what, &row);
            count += 1;
        }
        self.take(what, &count);
    }
}

/// Components are listed as what one query asks for, resources one by one; those a match does not have count as none.
macro_rules! parts {
    ($($name:literal, $often:expr, [$($row:ident($($component:ty),*)),*], [$($resource:ty),*];)*) => {
        pub const PARTS: [&str; COUNT] = [$($name),*];
        const COUNT: usize = [$($name),*].len();
        /// Whether a part is looked at in every tick.
        pub const OFTEN: [bool; COUNT] = [$($often),*];

        fn gather(part: &str, world: &World, sink: &mut Sink) {
            match part {
                $($name => {
                    $(sink.rows::<(Entity, $(&$component),*)>(world, stringify!($row));)*
                    $(sink.take(stringify!($resource), &world.get_resource::<$resource>());)*
                })*
                _ => unreachable!("no part is called {part}"),
            }
        }

        /// The types that are looked at together, where something has all of them.
        #[cfg(test)]
        fn looked_at() -> Vec<Vec<std::any::TypeId>> {
            let mut all = Vec::new();
            $(
                $(all.push(vec![$(std::any::TypeId::of::<$component>()),*]);)*
                $(all.push(vec![std::any::TypeId::of::<$resource>()]);)*
            )*
            all
        }
    };
}

// The macro above wants each part as: name, in every tick or not, rows, resources.
parts! {
    "movement", true, [unit(Unit, Pos, Prev, Height, Vel, Radius, Facing, Asleep, Contact, travel::Order, travel::Route)], [];
    "fighting", true, [unit(Unit, Health, fight::Gun, arms::Arms, Seen, works::garrison::Shelter, nation::science::Rest)],
        [Stats, arms::Tasks, rounds::Rounds, defence::Threats, mines::Mines, smoke::Smoke];
    "craft", true, [unit(Unit, air::Flight, ships::Helm), passenger(transport::Passenger)],
        [airfield::Airfields, transport::Lift, para::Jumps];
    "work", true, [unit(Unit, work::Work)], [pit::Pits, convoy::Convoys, nation::gifts::Convoys, works::level::Levels];
    "buildings", true, [building(Building, Health, fight::Gun)], [works::garrison::Posts, works::trench::Trenches];
    "economy", true, [], [economy::Economy, base::Rules, works::market::Market, works::barter::Barter, score::Score];
    "orders", true, [], [orders::Inbox, plans::Plans, groups::Groups, fronts::Fronts, ferry::Ferries,
        operations::Operations, layouts::Layouts, works::Jobs, nation::Jobs, designs::Designs];
    "nations", true, [], [nation::Nations, nation::powers::Powers, nation::regard::Regards, Relations, outcome::Outcome];
    "orbit", true, [], [orbital::Orbit];
    "machine", true, [], [machine::Machine];
    "land", false, [], [Land, works::territory::Territory, city::City];
    "ways", false, [], [Nav, Sea];
    "vision", false, [], [vision::Vision];
}

/// Resources in which nothing can go wrong that does not show elsewhere.
#[cfg(test)]
fn left_out() -> [std::any::TypeId; 7] {
    use std::any::TypeId;
    [
        // Emptied at the start of every tick; whatever harm they tell of is in the health of the units.
        TypeId::of::<Events>(),
        // How long the tick took.
        TypeId::of::<Timing>(),
        // Found out anew at the start of every tick.
        TypeId::of::<Present>(),
        // Made in the middle of a tick from units, buildings and vision; until then the next one still reads it.
        TypeId::of::<sight::Sight>(),
        // Room to work in.
        TypeId::of::<Solver>(),
        TypeId::of::<air::Sky>(),
        TypeId::of::<ships::Fleet>(),
    ]
}

/// The sums after one tick, in the order of `PARTS`. Large parts only have one every `EVERY` ticks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Sums(pub [Option<u64>; COUNT]);

impl Sums {
    /// Of every part.
    pub fn of(sim: &mut Sim) -> Self {
        Self::of_those(sim, |_| true)
    }

    /// Of those that have their turn after this tick; at the start all have.
    pub fn due(sim: &mut Sim) -> Self {
        let tick = sim.tick;
        Self::of_those(sim, |i| {
            // As far apart as they can be, so that no tick has to wait for two of them.
            let large = OFTEN.iter().filter(|o| !**o).count() as u32;
            let turn = OFTEN[..i].iter().filter(|o| !**o).count() as u32;
            OFTEN[i] || tick == 0 || tick % EVERY == turn * EVERY / large
        })
    }

    fn of_those(sim: &mut Sim, wanted: impl Fn(usize) -> bool + Sync) -> Self {
        sim.install(|world| {
            let world = &*world;
            let mut sums = [None; COUNT];
            sums.par_iter_mut().enumerate().for_each(|(i, sum)| {
                if wanted(i) {
                    let mut sink = Sink::Sum(Sum::default());
                    gather(PARTS[i], world, &mut sink);
                    if let Sink::Sum(done) = sink {
                        *sum = Some(done.0);
                    }
                }
            });
            Self(sums)
        })
    }

    /// Milliseconds it takes to look at each part, one after the other: the middle one of five tries.
    pub fn cost(sim: &mut Sim) -> [f32; COUNT] {
        std::array::from_fn(|part| {
            let mut tries = [(); 5].map(|()| {
                let start = std::time::Instant::now();
                std::hint::black_box(Self::of_those(sim, |i| i == part));
                start.elapsed().as_secs_f32() * 1000.0
            });
            tries.sort_by(f32::total_cmp);
            tries[2]
        })
    }

    /// The parts that both have looked at and that are not the same.
    pub fn apart(&self, other: &Self) -> Vec<&'static str> {
        let pairs = self.0.iter().zip(&other.0).zip(PARTS);
        let apart = pairs.filter(|((a, b), _)| a.is_some() && b.is_some() && a != b);
        apart.map(|(_, part)| part).collect()
    }
}

impl Display for Sums {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        for (i, sum) in self.0.iter().enumerate() {
            let gap = if i > 0 { " " } else { "" };
            match sum {
                Some(sum) => write!(f, "{gap}{sum:016x}")?,
                None => write!(f, "{gap}-")?,
            }
        }
        Ok(())
    }
}

impl std::str::FromStr for Sums {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let all = text.split(' ').map(|word| match word {
            "-" => Ok(None),
            word => u64::from_str_radix(word, 16).map(Some),
        });
        let all = all.collect::<Result<Vec<_>, _>>();
        let all = all.map_err(|e| format!("{e} in {text:?}"))?;
        let count = all.len();
        let all = all.try_into();
        all.map(Self)
            .map_err(|_| format!("{count} sums instead of {COUNT}"))
    }
}

/// The state itself, to lay beside that of another machine: each part in turn, a line for everything in it. Of the
/// large parts there is only the sum.
pub fn write_out(sim: &mut Sim) -> String {
    let sums = Sums::of(sim);
    sim.install(|world| {
        let mut text = String::new();
        for (i, part) in PARTS.into_iter().enumerate() {
            let sum = sums.0[i].unwrap_or_default();
            text.push_str(&format!("== {part} {sum:016x}\n"));
            if OFTEN[i] {
                let mut sink = Sink::Text(String::new());
                gather(part, world, &mut sink);
                if let Sink::Text(lines) = sink {
                    text.push_str(&lines);
                }
            }
        }
        text
    })
}

/// The sum of a single thing.
pub fn of(value: &impl Serialize) -> u64 {
    let mut sum = Sum::default();
    value.serialize(&mut sum).expect("no part has a map");
    sum.0
}

/// The sum of a file.
pub fn of_bytes(bytes: &[u8]) -> u64 {
    let mut sum = Sum::default();
    sum.bytes(bytes);
    sum.0
}

/// Mixes in number after number. Each step can be undone, so one that differs always changes the sum, unless a later
/// one makes up for it.
struct Sum(u64);

impl Default for Sum {
    fn default() -> Self {
        Self(0x9E37_79B9_7F4A_7C15)
    }
}

impl Sum {
    fn mix(&mut self, number: u64) {
        let mixed = (self.0 ^ number).wrapping_mul(0xD6E8_FEB8_6659_FD93);
        self.0 = mixed ^ (mixed >> 32);
    }

    fn bytes(&mut self, bytes: &[u8]) {
        self.mix(bytes.len() as u64);
        let (words, rest) = bytes.as_chunks::<8>();
        words.iter().for_each(|w| self.mix(u64::from_le_bytes(*w)));
        rest.iter().for_each(|b| self.mix(u64::from(*b)));
    }
}

#[derive(Debug)]
pub struct NoMaps(String);

impl Display for NoMaps {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for NoMaps {}

impl ser::Error for NoMaps {
    fn custom<T: Display>(message: T) -> Self {
        Self(message.to_string())
    }
}

type Done = Result<(), NoMaps>;

macro_rules! numbers {
    ($($name:ident: $type:ty),*) => {
        $(fn $name(self, v: $type) -> Done {
            self.mix(v as u64);
            Ok(())
        })*
    };
}

impl Serializer for &mut Sum {
    type Ok = ();
    type Error = NoMaps;
    type SerializeSeq = Self;
    type SerializeTuple = Self;
    type SerializeTupleStruct = Self;
    type SerializeTupleVariant = Self;
    type SerializeMap = ser::Impossible<(), NoMaps>;
    type SerializeStruct = Self;
    type SerializeStructVariant = Self;

    fn is_human_readable(&self) -> bool {
        false
    }

    numbers!(serialize_bool: bool, serialize_i8: i8, serialize_i16: i16, serialize_i32: i32, serialize_i64: i64,
        serialize_u8: u8, serialize_u16: u16, serialize_u32: u32, serialize_u64: u64, serialize_char: char);

    fn serialize_u128(self, v: u128) -> Done {
        self.mix(v as u64);
        self.mix((v >> 64) as u64);
        Ok(())
    }

    fn serialize_f32(self, v: f32) -> Done {
        self.serialize_u32(v.to_bits())
    }

    fn serialize_f64(self, v: f64) -> Done {
        self.serialize_u64(v.to_bits())
    }

    fn serialize_str(self, v: &str) -> Done {
        self.serialize_bytes(v.as_bytes())
    }

    fn serialize_bytes(self, v: &[u8]) -> Done {
        self.bytes(v);
        Ok(())
    }

    fn serialize_none(self) -> Done {
        self.serialize_bool(false)
    }

    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Done {
        self.mix(1);
        value.serialize(self)
    }

    fn serialize_unit(self) -> Done {
        Ok(())
    }

    fn serialize_unit_struct(self, _: &'static str) -> Done {
        Ok(())
    }

    fn serialize_unit_variant(self, _: &'static str, index: u32, _: &'static str) -> Done {
        self.serialize_u32(index)
    }

    fn serialize_newtype_struct<T: Serialize + ?Sized>(self, _: &'static str, value: &T) -> Done {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        index: u32,
        _: &'static str,
        value: &T,
    ) -> Done {
        self.mix(u64::from(index));
        value.serialize(self)
    }

    fn serialize_seq(self, count: Option<usize>) -> Result<Self, NoMaps> {
        // Without it, the end of one list could pass for the start of the next.
        let count =
            count.ok_or_else(|| NoMaps("a list that does not know how long it is".into()))?;
        self.mix(count as u64);
        Ok(self)
    }

    fn serialize_tuple(self, _: usize) -> Result<Self, NoMaps> {
        Ok(self)
    }

    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<Self, NoMaps> {
        Ok(self)
    }

    fn serialize_tuple_variant(
        self,
        _: &'static str,
        index: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self, NoMaps> {
        self.mix(u64::from(index));
        Ok(self)
    }

    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, NoMaps> {
        Err(NoMaps("a map has no order of its own".into()))
    }

    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Self, NoMaps> {
        Ok(self)
    }

    fn serialize_struct_variant(
        self,
        _: &'static str,
        index: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self, NoMaps> {
        self.mix(u64::from(index));
        Ok(self)
    }
}

macro_rules! lists {
    ($($trait:ident $name:ident($($key:ty)?)),*) => {
        $(impl ser::$trait for &mut Sum {
            type Ok = ();
            type Error = NoMaps;

            fn $name<T: Serialize + ?Sized>(&mut self, $(_: $key,)? value: &T) -> Done {
                value.serialize(&mut **self)
            }

            fn end(self) -> Done {
                Ok(())
            }
        })*
    };
}

lists!(
    SerializeSeq serialize_element(),
    SerializeTuple serialize_element(),
    SerializeTupleStruct serialize_field(),
    SerializeTupleVariant serialize_field(),
    SerializeStruct serialize_field(&'static str),
    SerializeStructVariant serialize_field(&'static str)
);

impl<T: Serialize> Serialize for Each<T> {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        self.0[..].serialize(to)
    }
}

/// Something for each owner in a plain array, which is too long for what `serde` can do by itself.
pub mod wide {
    use super::super::OWNERS;
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

    pub fn serialize<T: Serialize, S: Serializer>(
        all: &[T; OWNERS],
        to: S,
    ) -> Result<S::Ok, S::Error> {
        all[..].serialize(to)
    }

    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        from: D,
    ) -> Result<[T; OWNERS], D::Error> {
        let all = Vec::deserialize(from)?;
        let count = all.len();
        all.try_into()
            .map_err(|_| D::Error::custom(format!("{count} owners instead of {OWNERS}")))
    }
}

/// Pieces that a long list is cut into. The sums depend on how many there are, so it is the same for any number of
/// threads.
const PIECES: usize = 128;

/// A long list, on all threads. Whoever wants to read it gets it as it is.
pub fn many<T: Serialize + Sync, S: Serializer>(all: &[T], to: S) -> Result<S::Ok, S::Error> {
    if to.is_human_readable() {
        return all.serialize(to);
    }
    let pieces = all.par_chunks(all.len().div_ceil(PIECES).max(1));
    let sums: Vec<u64> = pieces.map(|piece| of(&piece)).collect();
    (all.len(), sums).serialize(to)
}

/// A set has no order; nobody may depend on the one it happens to have.
pub fn sorted<S: Serializer>(set: &EntityHashSet, to: S) -> Result<S::Ok, S::Error> {
    let mut all: Vec<Entity> = set.iter().copied().collect();
    all.sort_unstable();
    all.serialize(to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay::{Monkey, match_of};
    use crate::sim::maps::Choice;
    use crate::sim::outcome::Setup;
    use crate::sim::states;

    fn small() -> Sim {
        let map = Choice::named("plains", Some(2)).unwrap();
        start(Scenario::Match(match_of(map, 2, 7)))
    }

    fn start(scenario: Scenario) -> Sim {
        scenario.start(Settings {
            threads: 2,
            nav_threads: 1,
            repeatable: true,
            ..Settings::default()
        })
    }

    #[test]
    fn nothing_of_a_match_is_forgotten() {
        let mut sim = small();
        let mut monkey = Monkey::new(7);
        for _ in 0..1200 {
            monkey.play(&mut sim);
            sim.step();
        }
        nothing_is_forgotten(&sim.world);
        // Ships and aircraft from the start, and what only the world has.
        let world = Setup::of_the_world(&states::ALL[0], 32);
        for other in [Scenario::Strait, Scenario::Air(20), Scenario::Match(world)] {
            let mut sim = start(other);
            (0..20).for_each(|_| sim.step());
            nothing_is_forgotten(&sim.world);
        }
    }

    fn nothing_is_forgotten(world: &World) {
        // Those that every world of Bevy has, or gets with its first system, are not ours.
        let mut bare = World::new();
        bare.register_component::<bevy::ecs::schedule::Schedules>();
        let bare: Vec<_> = bare.components().iter_registered().collect();
        let bare: Vec<_> = bare.iter().map(|(_, c)| c.type_id()).collect();
        let rows = looked_at();
        let mut known = rows.concat();
        known.extend(left_out());
        // They have no names outside of a debug build; how large they are has to do.
        let all = world.components().iter_registered();
        let own = all.filter(|(_, c)| !bare.contains(&c.type_id()));
        let own: Vec<_> = own.map(|(id, c)| (id, c.type_id(), c.layout())).collect();
        assert!(own.len() > 50, "only {}", own.len());
        let forgotten = own
            .iter()
            .filter(|c| c.1.is_none_or(|t| !known.contains(&t)));
        // Another one of Bevy comes with the systems, a mark with nothing in it.
        let (marks, forgotten): (Vec<&_>, Vec<&_>) = forgotten.partition(|c| c.2.size() == 0);
        assert!(marks.len() <= 1, "marks that nobody looks at: {marks:?}");
        assert!(
            forgotten.is_empty(),
            "neither looked at nor left out: {forgotten:?}"
        );

        // A gun is looked at where a unit has it, which does not help that of a building: everything that a thing has
        // needs a row that this thing is in.
        for kind in world.archetypes().iter() {
            let has: Vec<_> = own.iter().filter(|c| kind.contains(c.0)).collect();
            let types: Vec<_> = has.iter().filter_map(|c| c.1).collect();
            let mine = rows
                .iter()
                .filter(|row| row.iter().all(|t| types.contains(t)));
            let mut seen: Vec<_> = mine.flatten().copied().collect();
            seen.extend(left_out());
            let missed = has
                .iter()
                .filter(|c| c.1.is_some_and(|t| !seen.contains(&t)));
            let missed: Vec<_> = missed.filter(|c| c.2.size() > 0).collect();
            assert!(
                missed.is_empty(),
                "a thing with {has:?} has {missed:?} that nobody looks at"
            );
        }
    }

    #[test]
    fn a_gun_of_a_building_counts() {
        let mut sim = small();
        (0..5).for_each(|_| sim.step());
        let before = Sums::of(&mut sim);
        let mut guns = sim
            .world
            .query_filtered::<&mut fight::Gun, With<Building>>();
        let mut gun = guns.iter_mut(&mut sim.world).next().unwrap();
        gun.reload[0] += 1;
        assert_eq!(before.apart(&Sums::of(&mut sim)), ["buildings"]);
    }

    #[test]
    fn the_large_parts_take_turns() {
        let mut sim = small();
        let mut looked = [0; COUNT];
        for tick in 0..=EVERY {
            let sums = Sums::due(&mut sim);
            let large = (0..COUNT).filter(|i| !OFTEN[*i] && sums.0[*i].is_some());
            assert!(tick == 0 || large.count() <= 1);
            (0..COUNT).for_each(|i| looked[i] += u32::from(sums.0[i].is_some()));
            sim.step();
        }
        // The large ones at the start and once more.
        assert_eq!(looked, OFTEN.map(|often| if often { EVERY + 1 } else { 2 }));
    }

    #[test]
    fn the_smallest_change_changes_only_its_part() {
        let mut sim = small();
        (0..5).for_each(|_| sim.step());
        let before = Sums::of(&mut sim);
        assert_eq!(before, Sums::of(&mut sim));
        assert!(crate::sim::record::nudge(&mut sim));
        assert_eq!(before.apart(&Sums::of(&mut sim)), ["movement"]);

        let before = Sums::of(&mut sim);
        let money = &mut sim.world.resource_mut::<economy::Economy>().side[1].money;
        *money = money.next_up();
        assert_eq!(before.apart(&Sums::of(&mut sim)), ["economy"]);
    }

    #[test]
    fn numbers_that_look_alike_are_different() {
        assert_ne!(of(&0.0f32), of(&-0.0f32));
        assert_ne!(
            of(&(vec![1u8], vec![2u8, 3])),
            of(&(vec![1u8, 2], vec![3u8]))
        );
        assert_ne!(of(&Some(0u8)), of(&None::<u8>));
        assert_ne!(of(&vec![1u8, 2]), of(&vec![2u8, 1]));
        assert_ne!(of(&(1u128 << 64)), of(&1u128));
    }

    #[test]
    fn sums_can_be_read_again() {
        let mut sim = small();
        assert!(Sums::due(&mut sim).0.iter().all(Option::is_some));
        sim.step();
        for all in [false, true] {
            let sums = if all {
                Sums::of(&mut sim)
            } else {
                Sums::due(&mut sim)
            };
            assert_eq!(sums.to_string().parse(), Ok(sums));
            assert_eq!(sums.0.iter().all(Option::is_some), all);
        }
        assert!("0 1 -".parse::<Sums>().is_err());
    }
}

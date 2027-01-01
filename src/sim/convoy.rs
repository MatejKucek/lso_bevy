//! Convoys, an experiment: whoever has them builds no trucks to carry goods. `work::plan` still finds out what has to be
//! brought where, but what is far away goes with a truck or a ship that is there at once at the place it starts from, for
//! a fee, and is gone when it has unloaded. Nobody gives orders to it. Whoever shoots it has shot the goods, and
//! nothing goes the same way again for a while, and longer each time. Workers dig, build and repair.
//!
//! Each convoy costs money, so each has to be worth it: how much is spent is said for each building (`Rides`). Without
//! money nothing goes, and workers only carry goods where no convoys are wanted. Nobody is stuck for ever: money comes in
//! without any goods.

use super::base::{self, NewUnit};
use super::economy::Economy;
use super::nation::{Nations, News, powers::Powers};
use super::travel::{Mode, Order, Route};
use super::units::{Chassis, Good, Goods, TICKS, UnitKind};
use super::work::{Work, at_door, deliver, dock, door, go};
use super::{Building, Each, Health, Pos, Sea, Unit};
use crate::nav::{Nav, NavMap};
use crate::same::SameAngle;
use bevy::math::Vec2;
use bevy::prelude::*;
use std::sync::OnceLock;

/// Workers carry what goes no farther than this over land, and what a building site needs if that is no farther than the
/// second. With 200 m for either, a side fell behind: vehicles are ten times as fast.
pub const NEAR: f32 = 0.0;
pub const SITES: f32 = 0.0;
/// The fee: something for each trip and as much again for each piece of the way that has begun. Ships take half.
/// At this rate they take about a seventh of the income of a computer player.
const FEE: f32 = 2.0;
const PIECE: f32 = 200.0;
/// Convoys one side can have under way, and ticks between two that leave the same building.
pub const MOST: usize = 32;
const APART: u32 = (3.0 * TICKS) as u32;
/// Ticks for which nothing goes a way on which a convoy was lost, or that cannot be gone. It is twice as long after each
/// further loss, so often at most, and starts anew when nothing has been lost there for a while.
const SHUT: u32 = (30.0 * TICKS) as u32;
const LONGER: u8 = 3;
const FORGETS: u32 = (300.0 * TICKS) as u32;
/// Ticks for which a side remembers where it has lost convoys.
pub const MOURNS: u32 = (120.0 * TICKS) as u32;
/// Goods for which a convoy sets off, and ticks after which it does for less.
pub const LOAD: i32 = 20;
pub const PATIENCE: u32 = (15.0 * TICKS) as u32;
/// The same when only full loads are to go.
pub const LONG: u32 = (60.0 * TICKS) as u32;
/// So many times the fee the goods have to be worth.
pub const WORTH: i32 = 4;
/// Ticks for loading and for unloading, and how often it looks for another place at the wall.
const HANDLE: u16 = 30;
const TRIES: u8 = 5;

/// What is spent on having goods brought to a building, or taken away from one that makes them.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Rides {
    /// When there is enough for it to be worth the fee, or somebody has waited for long.
    #[default]
    Usual,
    /// At once, however little it is.
    Swift,
    /// Only full loads.
    Full,
    /// Nothing: workers carry it.
    Never,
}

impl Rides {
    /// The one after this, for a button.
    pub fn next(self) -> Self {
        match self {
            Rides::Usual => Rides::Swift,
            Rides::Swift => Rides::Full,
            Rides::Full => Rides::Never,
            Rides::Never => Rides::Usual,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Rides::Usual => "Convoys: if worth it",
            Rides::Swift => "Convoys: at once",
            Rides::Full => "Convoys: only full",
            Rides::Never => "Convoys: none",
        }
    }
}

/// Why goods that are wanted somewhere do not come.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
pub enum Why {
    /// Nobody has any to give, or there is no way.
    Nobody,
    /// There is not enough for a load yet.
    Few,
    /// The goods are worth too little for the fee.
    Dear,
    /// There is no money for the fee.
    Money,
    /// The way is shut up to this tick.
    Shut(u32),
    /// As many as there may be are under way, or one has just left from there.
    Busy,
}

/// Goods that wait.
#[derive(Clone, Copy, serde::Serialize)]
pub struct Held {
    pub owner: u8,
    /// Where they are wanted, or the producer that wants to get rid of them.
    pub at: Entity,
    pub good: Good,
    pub why: Why,
    /// Tick since which they wait.
    pub since: u32,
}

/// A place where a side has lost a convoy.
#[derive(Clone, Copy, serde::Serialize)]
pub struct Grave {
    pub owner: u8,
    pub at: Vec2,
    pub tick: u32,
}

/// A way on which nothing goes.
#[derive(Clone, Copy, serde::Serialize)]
pub struct Shut {
    pub from: Entity,
    pub to: Entity,
    pub until: u32,
    /// Convoys lost there, one after the other.
    losses: u8,
}

/// Goods on their way.
#[derive(Clone, Copy, serde::Serialize)]
pub struct Convoy {
    pub owner: u8,
    pub good: Good,
    pub load: i32,
    pub fee: i32,
    pub unit: Entity,
    pub from: Entity,
    pub to: Entity,
    /// Where it is.
    pub at: Vec2,
    goal: Vec2,
    /// It has loaded and set off.
    left_home: bool,
    wait: u16,
    left: u32,
    tries: u8,
}

/// What has become of the convoys of one side since the start.
#[derive(Clone, Copy, Default, Debug, serde::Serialize)]
pub struct Tally {
    pub trips: u32,
    pub fees: f64,
    pub delivered: Goods,
    pub lost: Goods,
    pub shot: u32,
    /// Those that found no way.
    pub stuck: u32,
    /// Errands there was no money for.
    pub unpaid: u32,
}

#[derive(Resource, Clone, serde::Serialize)]
pub struct Convoys {
    /// Who has them.
    pub on: Each<bool>,
    pub near: f32,
    pub sites: f32,
    /// How many times the usual fee they cost.
    pub dear: f32,
    /// Machines that do not care about the convoys of others, or about their own, to compare.
    pub tame: Each<bool>,
    pub runs: Vec<Convoy>,
    /// Ways that are shut, or were not long ago.
    pub shut: Vec<Shut>,
    pub held: Vec<Held>,
    pub graves: Vec<Grave>,
    /// When the last one left each building.
    gone: Vec<(Entity, u32)>,
    pub tally: Each<Tally>,
}

impl Default for Convoys {
    fn default() -> Self {
        Self {
            on: Each::default(),
            near: NEAR,
            sites: SITES,
            dear: 1.0,
            tame: Each::default(),
            runs: Vec::new(),
            shut: Vec::new(),
            held: Vec::new(),
            graves: Vec::new(),
            gone: Vec::new(),
            tally: Each::default(),
        }
    }
}

/// What goes over land, and what over water.
pub fn vehicle(by_sea: bool) -> UnitKind {
    static SHIP: OnceLock<UnitKind> = OnceLock::new();
    if by_sea {
        *SHIP.get_or_init(|| UnitKind::find(Chassis::CargoShip, "Cargo").expect("a cargo ship"))
    } else {
        UnitKind::TRUCK
    }
}

/// A load that is to go from one building to another.
pub struct Load<'a> {
    pub owner: u8,
    pub from: (Entity, &'a Building),
    pub to: (Entity, &'a Building),
    pub good: Good,
    pub amount: i32,
    pub by_sea: bool,
}

impl Convoys {
    pub fn fee(&self, far: f32, by_sea: bool) -> i32 {
        let whole = FEE + FEE * (far / PIECE).ceil();
        let share = if by_sea { 0.5 } else { 1.0 };
        (whole * share * self.dear).ceil() as i32
    }

    /// Ways that have been open again for long are forgotten.
    pub fn tidy(&mut self, tick: u32) {
        self.shut.retain(|s| s.until + FORGETS > tick);
        self.gone.retain(|g| g.1 + APART > tick);
        self.graves.retain(|g| g.tick + MOURNS > tick);
    }

    /// Why nothing leaves here for there right now, whether it could be paid or not.
    pub fn waits(&self, owner: u8, from: Entity, to: Entity, tick: u32) -> Option<Why> {
        let mut shut = self.shut.iter();
        if let Some(s) = shut.find(|s| s.from == from && s.to == to && s.until > tick) {
            return Some(Why::Shut(s.until));
        }
        let own = self.runs.iter().filter(|r| r.owner == owner).count();
        (own >= MOST || self.gone.iter().any(|g| g.0 == from)).then_some(Why::Busy)
    }

    /// Tick since which this good waits there, if it does.
    pub fn since(&self, at: Entity, good: Good) -> Option<u32> {
        let mut held = self.held.iter();
        held.find(|h| h.at == at && h.good == good).map(|h| h.since)
    }

    /// Puts it on the road. The caller takes the goods and the money.
    pub fn send(
        &mut self,
        commands: &mut Commands,
        (nav, sea): (&Nav, &NavMap),
        powers: &Powers,
        load: Load,
    ) -> bool {
        let (map, tick) = (&*nav.map, nav.tick);
        let Load {
            owner,
            from: (from, a),
            to: (to, b),
            good,
            amount,
            by_sea,
        } = load;
        let kind = vehicle(by_sea);
        let def = kind.def();
        let seed = self.tally[owner as usize].trips;
        let ends = if by_sea {
            dock(sea, a, None, def.radius, def.beam)
                .and_then(|p| Some((p, dock(sea, b, Some(p), def.radius, def.beam)?)))
        } else {
            let out = a.at + Vec2::new(0.0, a.reach().y + def.radius + 1.0);
            map.nearest_free(out, None, 40).and_then(|out| {
                let start = door(map, a, out, def.radius, seed).unwrap_or(out);
                Some((start, door(map, b, start, def.radius, seed)?))
            })
        };
        let Some((start, goal)) = ends else {
            close(&mut self.shut, (from, to), tick, false);
            return false;
        };
        let far = a.at.distance(b.at);
        let unit = commands
            .spawn(NewUnit {
                health: powers.full(kind, owner),
                order: Order {
                    mode: Mode::Move,
                    goal: start,
                    reach: 6.0,
                },
                work: Work::trading(good, amount),
                ..base::unit(kind, owner, start, (goal - start).same_to_angle())
            })
            .id();
        let fee = self.fee(far, by_sea);
        self.gone.push((from, tick));
        self.runs.push(Convoy {
            owner,
            good,
            load: amount,
            fee,
            unit,
            from,
            to,
            at: start,
            goal,
            left_home: false,
            wait: HANDLE,
            // As much as everybody else who carries something has.
            left: ((far / def.speed * 4.0 + 45.0) * TICKS) as u32,
            tries: 0,
        });
        let tally = &mut self.tally[owner as usize];
        tally.trips += 1;
        tally.fees += f64::from(fee);
        true
    }
}

/// Shuts a way for a while, and for longer if convoys are lost there again and again.
fn close(shut: &mut Vec<Shut>, (from, to): (Entity, Entity), tick: u32, lost: bool) {
    let old = shut.iter().position(|s| s.from == from && s.to == to);
    let i = old.unwrap_or_else(|| {
        shut.push(Shut {
            from,
            to,
            until: 0,
            losses: 0,
        });
        shut.len() - 1
    });
    let way = &mut shut[i];
    // Those that left together and are lost together count as one.
    if lost && way.until <= tick {
        way.losses = (way.losses + 1).min(LONGER + 1);
    }
    let until = tick + (SHUT << way.losses.saturating_sub(1));
    way.until = way.until.max(until);
}

/// A place beside the building for this kind, that can be reached from `p`.
fn beside(ways: [&NavMap; 2], kind: UnitKind, b: &Building, p: Vec2, seed: u32) -> Option<Vec2> {
    let def = kind.def();
    if kind.sails() {
        dock(ways[1], b, Some(p), def.radius, def.beam)
    } else {
        door(ways[0], b, p, def.radius, seed)
    }
}

/// Moves them on.
pub fn drive(
    nav: Res<Nav>,
    sea: Res<Sea>,
    mut commands: Commands,
    mut convoys: ResMut<Convoys>,
    mut economy: ResMut<Economy>,
    mut nations: ResMut<Nations>,
    powers: Res<Powers>,
    mut buildings: Query<(Entity, &mut Building, &mut Health), Without<Unit>>,
    mut units: Query<(&Pos, &Unit, &mut Order, &mut Route, &mut Work)>,
) {
    if convoys.runs.is_empty() {
        return;
    }
    let ways = [&*nav.map, &*sea.0.map];
    let Convoys {
        runs,
        shut,
        tally,
        graves,
        ..
    } = &mut *convoys;
    runs.retain_mut(|run| {
        let tally = &mut tally[run.owner as usize];
        let g = run.good as usize;
        // Shot: everything on it is lost.
        let Ok((at, unit, mut order, mut route, mut work)) = units.get_mut(run.unit) else {
            tally.lost[g] += run.load;
            tally.shot += 1;
            close(shut, (run.from, run.to), nav.tick, true);
            graves.push(Grave {
                owner: run.owner,
                at: run.at,
                tick: nav.tick,
            });
            let (good, amount) = (run.good, run.load);
            nations.tell(run.owner, News::Waylaid { good, amount });
            return false;
        };
        let (p, kind) = (at.0, unit.kind);
        run.at = p;
        run.left = run.left.saturating_sub(1);
        if run.left == 0 || run.tries > TRIES {
            // It gives up: the goods are where they came from, and so is the money.
            let mut kept = 0;
            if let Ok((_, mut b, _)) = buildings.get_mut(run.from)
                && b.done
            {
                kept = run.load.min(b.kind.def().room[g] - b.stock[g]).max(0);
                b.stock[g] += kept;
            }
            tally.lost[g] += run.load - kept;
            tally.stuck += 1;
            tally.fees -= f64::from(run.fee);
            economy.side[run.owner as usize].money += f64::from(run.fee);
            close(shut, (run.from, run.to), nav.tick, false);
            commands.entity(run.unit).despawn();
            return false;
        }
        if !run.left_home {
            // Its goods were still in the building that is gone; only the fee comes back.
            if buildings.get(run.from).is_err() {
                tally.lost[g] += run.load;
                tally.fees -= f64::from(run.fee);
                economy.side[run.owner as usize].money += f64::from(run.fee);
                commands.entity(run.unit).despawn();
                return false;
            }
            run.wait = run.wait.saturating_sub(1);
            if run.wait == 0 {
                (run.left_home, run.wait) = (true, HANDLE);
                go(&mut order, &mut route, Some(run.goal));
            }
            return true;
        }
        if let Ok((_, mut b, mut health)) = buildings.get_mut(run.to) {
            if !at_door(&b, p, kind.def().radius) {
                // Stopped by the crowd in front of the door: another place at the wall.
                if route.arrived || order.goal != run.goal {
                    run.tries += 1;
                    let goal = beside(ways, kind, &b, p, run.left);
                    run.goal = goal.unwrap_or(p);
                    go(&mut order, &mut route, goal);
                }
                return true;
            }
            if !route.arrived {
                order.goal = p;
                *route = Route::REST;
            }
            run.goal = order.goal;
            run.wait = run.wait.saturating_sub(1);
            if run.wait > 0 {
                return true;
            }
            let full = powers.walls(b.kind, b.owner);
            let taken = deliver(&mut b, &mut health, full, run.good, run.load);
            tally.delivered[g] += taken;
            run.load -= taken;
            work.load = run.load;
        }
        // Whatever is left over goes to the nearest store, and is lost if there is none.
        let room = |b: &Building| b.kind.def().room[g] - b.stock[g];
        let store = (run.load > 0)
            .then(|| {
                buildings
                    .iter()
                    .filter(|(id, b, _)| {
                        let own = b.owner == run.owner && b.done && b.kind.stores();
                        own && *id != run.to && room(b) > 0
                    })
                    .filter_map(|(id, b, _)| Some((id, b.at, beside(ways, kind, b, p, run.left)?)))
                    .min_by(|a, b| {
                        let far = |at: Vec2| at.distance_squared(p);
                        far(a.1).total_cmp(&far(b.1)).then(a.0.cmp(&b.0))
                    })
            })
            .flatten();
        let Some((store, _, goal)) = store else {
            tally.lost[g] += run.load;
            commands.entity(run.unit).despawn();
            return false;
        };
        (run.to, run.goal, run.wait) = (store, goal, HANDLE);
        go(&mut order, &mut route, Some(goal));
        true
    });
}

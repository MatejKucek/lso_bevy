//! War at sea and across it. Where one cannot walk to the enemy, warships keep the coast and shell what stands near
//! it, and cargo ships take the army over.

use super::navy::{hears, is_carrier, is_sub};
use super::power::{Mix, Punch};
use super::senses::Man;
use super::sites::{beside, home_region};
use super::war::{Plan, Squad};
use super::{Mind, Orders, View};
use crate::nav::NavMap;
use crate::same::{self, Same};
use crate::sim::buildings::BuildingKind;
use crate::sim::ferry;
use crate::sim::orders::Command;
use crate::sim::travel::Mode;
use crate::sim::units::{Domain, TICKS, UnitKind};
use bevy::math::Vec2;
use bevy::prelude::Entity;

/// Seats of all who go across at once, for each ship that takes them, and how many ships at most.
const SEATS: u32 = 60;
const SHIPS: usize = 6;
/// As many go for a place that is too strong for those.
const FERRIES: usize = 14;
/// Ticks after which those who are across set out without the others.
const PATIENCE: u32 = (200.0 * TICKS) as u32;
/// So many groups are on their way at once at most, and this close to the harbour a ship is back.
const GROUPS: usize = 3;
/// Ships that go together at least: a few men alone are lost.
const LEAST: usize = 2;
const BACK: f32 = 1300.0;
/// So long it waits after a group has left until half of all ships are back for the next one. Those who come in twos are
/// shot one after the other.
const GATHERS: u32 = (240.0 * TICKS) as u32;
/// Ticks after which those whom no ship has taken go home again.
const BOARDS: u32 = (120.0 * TICKS) as u32;
/// Enemy warships this close to the harbour sink what comes out of it, and those of its own up to here help.
const HARBOUR: f32 = 1800.0;
const HELP: f32 = 2600.0;
/// So close submarines go to a ship.
const CLOSE: f32 = 700.0;
/// Odds from which on it fights for its harbour. Whoever waits there is shot at anyway.
const DEFENDS: f32 = 0.8;
/// Share of the enemy fleet it has met that still counts after a minute. Ships do not go away by themselves: with a fifth
/// less each minute it thought that it was twice as strong after three, against a fleet as large as its own.
const FADES: f32 = 0.95;
/// Shares of the money for units that go into warships: where one can walk, across the sea, and as long as the sea there
/// is not its own.
const SHARES: [f32; 3] = [0.1, 0.25, 0.45];
/// Warships that set out together at least.
const FLEET: usize = 5;

/// Units on their way over the water.
#[derive(serde::Serialize)]
struct Landing {
    /// Where they get out.
    at: Vec2,
    /// Those who are not ashore yet.
    units: Vec<Entity>,
    /// Ships that are there for them.
    ships: Vec<Entity>,
    since: u32,
    /// The first ones have gone on.
    begun: bool,
}

#[derive(Default, serde::Serialize)]
pub struct Planner {
    /// One cannot walk to where the enemy is, or probably is.
    pub across: bool,
    due: u32,
    landings: Vec<Landing>,
    /// When the last one left.
    left: u32,
    /// Money that has gone into warships.
    pub spent: f32,
    /// Where the warships are.
    fleet: Option<(Vec2, u32)>,
    /// The most warships of the enemy it has met at once. It forgets them slowly.
    rivals: Mix,
    /// How a fight of all its warships against those would end.
    pub odds: f32,
    /// Tick up to which all of them fight for the harbour.
    pub defends: u32,
}

/// The nearest water of this part of the sea, looked for in steps of a few metres.
pub(super) fn water_near(sea: &NavMap, p: Vec2, region: Option<u32>, reach: f32) -> Option<Vec2> {
    const STEP: f32 = 16.0;
    let rings = (reach / STEP) as i32;
    let first = sea.gap(p, region, reach as i32 + 1)? / STEP as i32;
    (first..=rings).find_map(|ring| {
        let count = (ring * 6).max(1);
        (0..count)
            .map(|i| i as f32 / count as f32 * std::f32::consts::TAU)
            .map(|angle| p + same::from_angle(angle) * ring as f32 * STEP)
            .find(|p| {
                let here = sea.region(*p);
                here.is_some() && (region.is_none() || here == region)
            })
    })
}

impl Mind {
    /// The part of the sea its harbour is at.
    pub(super) fn waters(&self, view: &View) -> Option<(Vec2, u32)> {
        let sea = &*view.sea.0.map;
        if sea.is_closed() {
            return None;
        }
        let yards = self.senses.own(BuildingKind::Shipyard);
        let ports = yards.map(|h| h.b.at).chain([self.senses.home]);
        ports
            .filter_map(|p| water_near(sea, p, None, 500.0))
            .find_map(|p| Some((p, sea.region(p)?)))
    }

    pub fn sail(&mut self, view: &View, orders: &mut Orders) {
        if view.sea.0.map.is_closed() {
            return;
        }
        let tick = self.senses.tick;
        if tick >= self.sea.due {
            self.sea.due = tick + (20.0 * TICKS) as u32;
            let map = &*view.nav.map;
            let region = home_region(map, self.senses.home);
            let there = self.senses.nearest_ashore(self.senses.home).map(|m| m.at);
            let there = there.or_else(|| self.suspect());
            // The ground under his buildings is not free, but the ground beside them is.
            self.sea.across = there.is_some_and(|p| beside(map, p, region).is_none());
        }
        let Some((port, waters)) = self.waters(view) else {
            return;
        };
        self.count_fleets();
        if !self.hold_harbour(port, orders) {
            self.patrol(view, port, waters, orders);
        }
        // Those who are on their way are not forgotten when he has nothing left there that is known.
        if self.sea.across || !self.sea.landings.is_empty() {
            self.land(view, port, waters, orders);
        }
    }

    /// Whose sea it is.
    fn count_fleets(&mut self) {
        let mut own = Mix::default();
        let ships = self.senses.men.iter();
        let ships = ships.filter(|m| m.kind.sails() && m.kind.fights() && !is_carrier(m.kind));
        ships.for_each(|m| own.add(&Punch::of_unit(m.kind), m.health));
        let mut met = Mix::default();
        let foes = self.senses.foes.iter();
        let foes = foes.filter(|f| f.kind.sails() && f.kind.fights());
        foes.for_each(|f| met.add(&Punch::of_unit(f.kind), 1.0));
        let mut rivals = Mix::default();
        let passed = self.traits.every as f32 / (60.0 * TICKS);
        rivals.join(&self.sea.rivals, FADES.same_powf(passed));
        if met.strength() >= rivals.strength() {
            rivals = met;
        }
        self.sea.rivals = rivals;
        self.sea.odds = own.against(&rivals);
    }

    /// Share of the money for units that goes into warships.
    pub(super) fn fleet_share(&self) -> f32 {
        let [walks, across, contested] = SHARES;
        match self.sea.across {
            false => walks,
            true if self.traits.answers && self.sea.odds < self.traits.nerve => contested,
            true => across,
        }
    }

    /// All that fights on the water or under it goes for enemies before the harbour together, unless they are too many.
    fn hold_harbour(&mut self, port: Vec2, orders: &mut Orders) -> bool {
        if !self.traits.answers {
            return false;
        }
        let tick = self.senses.tick;
        let foes = self.senses.foes.iter();
        let foes = foes.filter(|f| f.kind.sails() && f.kind.fights());
        let near = foes.map(|f| (f.at.distance(port), f.at));
        let near = near.filter(|f| f.0 < HARBOUR);
        let Some((_, goal)) = near.min_by(|a, b| a.0.total_cmp(&b.0)) else {
            return false;
        };
        if tick < self.sea.defends {
            return true;
        }
        let ships = self.senses.men.iter();
        let ships = ships.filter(|m| m.kind.sails() && m.kind.fights() && !is_carrier(m.kind));
        let ships: Vec<&Man> = ships.filter(|m| m.at.distance(port) < HELP).collect();
        let mut mix = Mix::default();
        for ship in &ships {
            mix.add(&Punch::of_unit(ship.kind), ship.health);
        }
        if mix.against(&self.senses.enemy_near(goal, 900.0, false)) < DEFENDS {
            return false;
        }
        self.sea.defends = tick + (10.0 * TICKS) as u32;
        // Whoever has somebody in range stays there, but submarines go on until they are close.
        let goes = |m: &&&Man| !m.fights || is_sub(m.kind) && m.at.distance(goal) > CLOSE;
        let units: Vec<Entity> = ships.iter().filter(goes).map(|m| m.id).collect();
        if !units.is_empty() {
            orders.push(Command::Go {
                units,
                goal,
                mode: Mode::Attack,
            });
        }
        true
    }

    /// Warships wait at home until there are enough of them, and go for what they can reach from the water.
    fn patrol(&mut self, view: &View, port: Vec2, waters: u32, orders: &mut Orders) {
        let tick = self.senses.tick;
        // Submarines hunt on their own, and a carrier stays where nobody shoots at it.
        // Those who hear submarines guard the harbour.
        let guards = |m: &Man| self.traits.answers && hears(m.kind);
        let ship = |m: &&Man| Self::is_warship(m.kind) && !is_carrier(m.kind) && !guards(m);
        let ships: Vec<Man> = self.senses.men.iter().filter(ship).copied().collect();
        if ships.is_empty() {
            return;
        }
        let mut mix = Mix::default();
        for s in &ships {
            mix.add(&Punch::of_unit(s.kind), s.health);
        }
        let sea = &*view.sea.0.map;
        let hostile = self.senses.foes.iter().filter(|f| f.kind.sails());
        let close = hostile
            .clone()
            .map(|f| (f.at.distance(port), f.at))
            .filter(|f| f.0 < 1500.0)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let fresh = self
            .sea
            .fleet
            .is_some_and(|f| tick - f.1 < (25.0 * TICKS) as u32);
        if fresh {
            return;
        }
        let goal = if let Some((_, at)) = close {
            Some(at)
        } else if ships.len() >= FLEET && mix.against(&self.sea.rivals) > self.traits.nerve {
            // Nobody looks for a fight that is even.
            let from = ships.iter().map(|s| s.at).sum::<Vec2>() / ships.len() as f32;
            let foes = hostile.map(|f| f.at);
            let marks = self
                .senses
                .marks
                .iter()
                .filter(|m| !m.kind.is_wall())
                .map(|m| m.at);
            let mut list: Vec<Vec2> = marks.chain(foes).collect();
            list.sort_by(|a, b| a.distance(from).total_cmp(&b.distance(from)));
            let nerve = self.traits.nerve;
            let reach = list.into_iter().take(16).filter_map(|p| {
                let at = water_near(sea, p, Some(waters), 700.0)?;
                let odds = mix.against(&self.senses.enemy_near(at, 900.0, false));
                (odds > nerve).then_some(at)
            });
            // Nothing known: they look where he may be.
            reach.into_iter().next().or_else(|| {
                let suspect = self.suspect().filter(|_| self.senses.marks.is_empty())?;
                water_near(sea, suspect, Some(waters), 1200.0)
            })
        } else {
            None
        };
        let Some(goal) = goal else { return };
        self.sea.fleet = Some((goal, tick));
        let idle = ships.iter().filter(|s| !s.fights);
        let units: Vec<Entity> = idle.map(|s| s.id).collect();
        if !units.is_empty() {
            orders.push(Command::Go {
                units,
                goal,
                mode: Mode::Attack,
            });
        }
    }

    /// A place on the shore from which one can walk to the target, where not many shoot.
    fn beach(&self, view: &View, target: Vec2, waters: u32) -> Option<Vec2> {
        let (map, sea) = (&*view.nav.map, &*view.sea.0.map);
        let ground = home_region(map, target)?;
        let places = (0..216).filter_map(|i| {
            let way = same::from_angle((i % 24) as f32 / 24.0 * std::f32::consts::TAU);
            let p = target + way * (130.0 + 120.0 * (i / 24) as f32);
            let p = beside(map, p, Some(ground))?;
            water_near(sea, p, Some(waters), 130.0)?;
            let foes = self.senses.guards_near(p, 700.0).strength();
            // Warships sink whoever comes, and shell those who get out.
            let foes = foes
                + if self.senses.shelled(p) > 0.0 {
                    1500.0
                } else {
                    0.0
                };
            // A few hundred metres from his houses they have time to get out.
            let far = (p.distance(target) - 400.0).abs();
            Some((foes / 1500.0 + far / 800.0, p))
        });
        let best = places.min_by(|a, b| a.0.total_cmp(&b.0));
        best.map(|b| b.1)
    }

    /// Those who are ashore go on together once most of them are, and the others follow them.
    fn go_ashore(&mut self, view: &View, port: Vec2, orders: &mut Orders) {
        let tick = self.senses.tick;
        let map = &*view.nav.map;
        let home = home_region(map, self.senses.home);
        let rally = self.war.rally.unwrap_or(self.senses.home);
        let mut landings = std::mem::take(&mut self.sea.landings);
        for landing in &mut landings {
            let shore = map.region(landing.at);
            let (mut ashore, mut behind) = (Vec::new(), Vec::new());
            let own = self.senses.men.iter();
            for m in own.filter(|m| landing.units.contains(&m.id)) {
                let here = map.region(m.at);
                if here == shore && m.at.distance(landing.at) < 700.0 {
                    ashore.push(m.id);
                } else if here == home {
                    behind.push(m.id);
                }
            }
            let aboard = &self.senses.aboard;
            let men = &self.senses.men;
            landing
                .units
                .retain(|id| aboard.contains(id) || men.iter().any(|m| m.id == *id));
            behind.retain(|id| !aboard.contains(id));
            let waited = tick - landing.since;
            // A cargo ship needs its time for a wide sea.
            let sail = port.distance(landing.at) / 16.0 * TICKS * 3.0;
            let late = waited > PATIENCE + sail as u32;
            let most = ashore.len() * 5 >= landing.units.len() * 3;
            if !ashore.is_empty() && (landing.begun || most || late) {
                landing.begun = true;
                landing.units.retain(|id| !ashore.contains(id));
                let goal = self.senses.nearest_ashore(landing.at).map(|m| m.at);
                let goal = goal.or_else(|| self.suspect()).unwrap_or(landing.at);
                orders.push(Command::Go {
                    units: ashore.clone(),
                    goal,
                    mode: Mode::Attack,
                });
                self.war.squads.push(Squad::new(ashore, goal, tick));
            }
            if waited > BOARDS && !behind.is_empty() {
                landing.units.retain(|id| !behind.contains(id));
                orders.push(Command::Go {
                    units: behind,
                    goal: rally,
                    mode: Mode::Move,
                });
            }
            if late {
                landing.units.clear();
            }
        }
        landings.retain(|l| !l.units.is_empty());
        self.sea.landings = landings;
    }

    fn land(&mut self, view: &View, port: Vec2, waters: u32, orders: &mut Orders) {
        self.go_ashore(view, port, orders);
        // Nobody leaves while the base is attacked, or into the torpedoes of those who lie in wait.
        if self.war.alarmed || self.is_blocked() || self.sea.landings.len() >= GROUPS {
            return;
        }
        let ships = self.idle_ships(view, port);
        let least = if self.senses.tick < self.sea.left + GATHERS {
            (self.senses.boats.len() / 2).clamp(LEAST, SHIPS)
        } else {
            LEAST
        };
        if ships.len() < least {
            return;
        }
        // As few as it takes, so that others are left for the next ones, or else all.
        if ships.len() > SHIPS && self.embark(view, &ships[..SHIPS], least, (port, waters), orders)
        {
            return;
        }
        self.embark(view, &ships, least, (port, waters), orders);
    }

    /// All cargo ships but one, which goes on hauling, as far as they are at the harbour and not there for others.
    ///
    /// Those who go on board look for a ship themselves, so it may be one that was meant for others. With another order it
    /// would keep them on board for the rest of the match.
    pub(super) fn idle_ships(&self, view: &View, port: Vec2) -> Vec<Entity> {
        let landings = self.sea.landings.iter();
        let away: Vec<Entity> = landings.flat_map(|l| l.ships.iter().copied()).collect();
        let ships = self.senses.boats.iter().skip(1);
        let ships = ships.filter(|(id, at)| {
            at.distance(port) < BACK && !away.contains(id) && view.lift.load(*id).is_none()
        });
        ships.map(|s| s.0).take(FERRIES).collect()
    }

    /// Sends as many as these ships take over the sea, if they are enough. Returns whether they go.
    fn embark(
        &mut self,
        view: &View,
        ships: &[Entity],
        least: usize,
        home: (Vec2, u32),
        orders: &mut Orders,
    ) -> bool {
        let (port, waters) = home;
        let (tick, owner) = (self.senses.tick, self.owner);
        let map = &*view.nav.map;
        let there = self.senses.nearest_ashore(self.senses.home).map(|m| m.at);
        let Some(target) = there.or_else(|| self.suspect()) else {
            return false;
        };
        let region = home_region(map, self.senses.home);
        let seats = SEATS * ships.len() as u32;
        let mut units: Vec<Entity> = Vec::new();
        let mut taken = 0;
        let mut mix = Mix::default();
        let free = self.free();
        // Vehicles first; people fill what is left.
        for people in [false, true] {
            for i in &free {
                let man = &self.senses.men[*i];
                let needs = u32::from(crate::sim::transport::needs(man.kind));
                let fits = man.kind.is_person() == people && taken + needs <= seats;
                if fits && man.health > 0.5 && !man.fights && map.region(man.at) == region {
                    taken += needs;
                    units.push(man.id);
                    mix.add(&Punch::of_unit(man.kind), man.health);
                }
            }
        }
        // Those that go are full.
        if taken * 10 < least as u32 * SEATS * 8 {
            return false;
        }
        let ships = &ships[..ships.len().min(taken.div_ceil(SEATS) as usize)];
        let Some(at) = self.beach(view, target, waters) else {
            return false;
        };
        let foes = self.senses.guards_near(at, 900.0);
        if mix.against(&foes) < self.traits.nerve {
            return false;
        }
        let gather = self.war.rally.unwrap_or(port);
        let berth = water_near(&view.sea.0.map, gather, Some(waters), 600.0).unwrap_or(port);
        orders.push(Command::Go {
            units: ships.to_vec(),
            goal: berth,
            mode: Mode::Move,
        });
        orders.push(Command::Ferry(ferry::Job::Go {
            owner,
            units: units.clone(),
            goal: at,
        }));
        self.war.taken.extend(units.iter().copied());
        self.sea.left = tick;
        self.sea.landings.push(Landing {
            at,
            units,
            ships: ships.to_vec(),
            since: tick,
            begun: false,
        });
        true
    }

    /// Those who wait for a ship or are on one have nothing else to do.
    pub fn at_sea(&self) -> impl Iterator<Item = Entity> {
        self.sea
            .landings
            .iter()
            .flat_map(|l| l.units.iter().copied())
    }

    /// Warships that make sense in these waters.
    pub fn is_warship(kind: UnitKind) -> bool {
        kind.def().domain == Domain::Water && kind.fights()
    }
}

impl Squad {
    /// Those who cannot come home by themselves.
    pub(super) fn new(units: Vec<Entity>, goal: Vec2, since: u32) -> Self {
        Self {
            number: 0,
            units,
            plan: Plan::Attack,
            goal,
            since,
            across: true,
        }
    }
}

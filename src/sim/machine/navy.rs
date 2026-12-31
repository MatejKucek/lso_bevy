//! Submarines, which hunt ships and lie in wait before the harbours of the enemy, and the aircraft carrier, which
//! brings the planes closer to him.

use super::air::EXPOSED;
use super::production::{Need, is_fighter};
use super::sea::water_near;
use super::senses::{Foe, Man};
use super::{Mind, Orders, View};
use crate::nav::NavMap;
use crate::sim::airfield::SLOTS;
use crate::sim::buildings::BuildingKind;
use crate::sim::orders::Command;
use crate::sim::rounds::Target;
use crate::sim::travel::Mode;
use crate::sim::units::{Chassis, Class, Domain, TICKS, UnitKind};
use crate::sim::weapons::Armor;
use bevy::math::Vec2;
use bevy::prelude::Entity;
use std::sync::OnceLock;

/// Ticks between two looks.
const LOOKS: u32 = (10.0 * TICKS) as u32;
/// Minutes from which on it wants submarines, and a carrier.
const DIVES: f32 = 8.0;
const FLIES: f32 = 14.0;
/// Submarines it wants at most, and those that go out together at least.
const MOST: usize = 4;
const PACK: usize = 2;
/// So many it wants at most when it is besieged, and enemy ships this near to its base besiege it: a bit more than their
/// guns reach. On a narrow sea he lies in his own harbour not much further away.
const SWARM: usize = 6;
const SIEGE: f32 = 1650.0;
/// A cargo ship that is lost this near to the harbour without anybody in sight was sunk by a submarine, and for so long
/// after that the place is searched.
const NEAR: f32 = 1500.0;
const HAUNTS: u32 = (90.0 * TICKS) as u32;
/// Destroyers that search it, and how much longer it waits for the first of them.
const HUNTERS: usize = 2;
const LONGER: u32 = 4;
/// Around a place this is what can find and sink them.
const HEARD: f32 = 900.0;
/// How close to the enemy a carrier goes, and what is around it there.
const APART: f32 = 1400.0;
const AROUND: f32 = 1300.0;
/// Share of the way to the enemy that is left from there at most, or no plane moves.
const SAVES: f32 = 0.75;
/// Below this share of its health it goes home.
const HURT: f32 = 0.5;
/// So many times its price the army has to have cost before it buys one, and planes that make it worth it.
const RICH: f32 = 10.0;
const WINGS: usize = 4;
/// How far off the harbour they wait, so that new ships get out.
const OFF: f32 = 260.0;

#[derive(Default, serde::Serialize)]
pub struct Planner {
    pub(super) due: u32,
    /// Where the carrier is to be.
    pub station: Option<Vec2>,
    /// The yard that gets everything first until it has begun one.
    pub hurries: Option<Entity>,
    /// The cargo ships and hunters at the last look, and where and when one of them was sunk by somebody who was not seen.
    boats: Vec<(Entity, Vec2)>,
    pub(super) haunted: Option<(Vec2, u32)>,
}

/// The ship planes can live on.
pub fn carrier() -> UnitKind {
    static KIND: OnceLock<UnitKind> = OnceLock::new();
    *KIND.get_or_init(|| UnitKind::find(Chassis::Carrier, "AA").expect("a carrier"))
}

/// What gets rid of submarines that lie in wait before a yard. Ships leave it one by one, and two of these sink two of
/// them. Corvettes and small submarines are sunk before they have hit anybody, however many come.
pub fn hunter() -> UnitKind {
    static KIND: OnceLock<UnitKind> = OnceLock::new();
    *KIND.get_or_init(|| UnitKind::find(Chassis::Destroyer, "ASW").expect("a destroyer"))
}

/// The submarine that sinks others of its kind.
fn diver() -> UnitKind {
    static KIND: OnceLock<UnitKind> = OnceLock::new();
    *KIND.get_or_init(|| UnitKind::find(Chassis::Submarine, "ASW").expect("a submarine"))
}

/// A ship that hears submarines.
pub fn hears(kind: UnitKind) -> bool {
    kind.def().domain == Domain::Water && kind.def().role == "ASW"
}

pub fn is_sub(kind: UnitKind) -> bool {
    kind.def().domain == Domain::Deep && kind.fights()
}

pub fn is_carrier(kind: UnitKind) -> bool {
    kind.def().class == Class::Carrier
}

/// A plane that attacks from a deck.
fn strikes(m: &Man) -> bool {
    m.kind.needs_runway()
        && m.kind.fights()
        && !is_fighter(m.kind)
        && m.kind.def().class != Class::Bomber
}

impl Mind {
    /// Warships of the enemy that lie before its base while its own are not clearly stronger. They shell the yard and every
    /// truck from where nothing on land hits them.
    fn besiegers(&self) -> usize {
        let home = self.senses.home;
        if !self.traits.answers || !self.sea.across || self.sea.odds > self.traits.nerve {
            return 0;
        }
        let ships = self.senses.foes.iter();
        let ships = ships.filter(|f| f.kind.sails() && f.kind.fights() && !is_sub(f.kind));
        ships.filter(|f| f.at.distance(home) < SIEGE).count()
    }

    pub fn is_besieged(&self) -> bool {
        self.besiegers() > 0
    }

    /// Where a submarine of the enemy lies in wait before its harbour. Nobody sees it there, only that ships are lost.
    fn haunted(&self) -> Option<Vec2> {
        let hunts = self.senses.men.iter().any(|m| hears(m.kind));
        let lasts = if hunts { HAUNTS } else { HAUNTS * LONGER };
        let fresh = |h: &(Vec2, u32)| self.senses.tick < h.1 + lasts;
        self.navy.haunted.filter(fresh).map(|h| h.0)
    }

    /// No ship gets out of its harbour, because of those who besiege it or lie in wait there.
    pub fn is_blocked(&self) -> bool {
        self.is_besieged() || self.haunted().is_some()
    }

    fn count_boats(&mut self, port: Vec2) {
        let tick = self.senses.tick;
        let hunters = self.senses.men.iter().filter(|m| hears(m.kind));
        let there = hunters.map(|m| (m.id, m.at));
        let there: Vec<_> = there.chain(self.senses.boats.iter().copied()).collect();
        let is_there = |id: Entity| there.iter().any(|b| b.0 == id);
        let mut lost = self.navy.boats.iter().filter(|b| !is_there(b.0));
        let sunk = lost.find(|b| b.1.distance(port) < NEAR && self.senses.shelled(b.1) <= 0.0);
        if let Some((_, at)) = sunk.filter(|_| self.traits.answers) {
            self.navy.haunted = Some((*at, tick));
        }
        self.navy.boats = there;
    }

    /// Hunters it still needs.
    pub(super) fn hunters_wanted(&self, view: &View) -> usize {
        if self.haunted().is_none() || self.is_besieged() {
            return 0;
        }
        self.missing(view, hunter(), HUNTERS)
    }

    /// Those who can stand up to a submarine look for it where the last ship was sunk.
    fn search(&self, place: Vec2, orders: &mut Orders) {
        let goes = |m: &&Man| {
            let big = is_sub(m.kind) && m.kind.def().class != Class::LightSub;
            (big || hears(m.kind)) && !m.fights && m.at.distance(place) > 150.0
        };
        let units: Vec<Entity> = self.senses.men.iter().filter(goes).map(|m| m.id).collect();
        if !units.is_empty() {
            orders.push(Command::Go {
                units,
                goal: place,
                mode: Mode::Attack,
            });
        }
    }

    /// The submarine that breaks a siege: the one it can have the soonest, because the yard does not stand for long. But a
    /// small one is sunk at once where another submarine waits for it.
    pub(super) fn cheap_sub(&self) -> Option<UnitKind> {
        let mut yards = self.senses.own(BuildingKind::Shipyard);
        let yard = yards.next().map_or(self.senses.home, |h| h.b.at);
        let mut foes = self.senses.foes.iter().filter(|f| is_sub(f.kind));
        if foes.any(|f| f.at.distance(yard) < NEAR) {
            return Some(diver());
        }
        let all = self.production.best[Need::Deep as usize].iter();
        all.map(|b| b.0).min_by_key(|k| k.def().cost.money)
    }

    /// What gets it out of its harbour again is ordered, and the yard lacks goods for it.
    pub(super) fn help_waits(&self, queue: &[UnitKind]) -> bool {
        let help = queue.iter().find(|k| is_sub(**k) || **k == hunter());
        let Some(help) = help.filter(|_| self.is_blocked()) else {
            return false;
        };
        let needs = help.def().cost.goods;
        let yards = self.senses.own(BuildingKind::Shipyard);
        let mut yards = yards.filter(|h| h.b.done);
        yards.any(|h| (0..3).any(|g| h.b.stock[g] < needs[g]))
    }

    /// Money that is kept for the next hunter or submarine as long as nobody gets out of the harbour. Nothing else gets rid
    /// of the ships so cheaply, and whatever else it buys is shelled.
    pub(super) fn ransom(&self, view: &View) -> f32 {
        let mut yards = self.senses.own(BuildingKind::Shipyard);
        if !self.is_blocked() || !yards.any(|h| h.b.done && h.b.making.is_none()) {
            return 0.0;
        }
        let help = if self.hunters_wanted(view) > 0 {
            Some(hunter())
        } else {
            self.cheap_sub().filter(|_| self.subs_wanted(view) > 0)
        };
        help.map_or(0.0, |k| k.def().cost.money as f32)
    }

    /// Submarines it still needs. They are only good against ships.
    pub fn subs_wanted(&self, view: &View) -> usize {
        let none = self.production.best[Need::Deep as usize].is_empty();
        if !self.traits.answers || !self.sea.across || none {
            return 0;
        }
        // Earlier only to win back its own waters.
        let lost = self.minutes() > 2.0 && self.sea.odds < 1.0;
        let siege = self.besiegers();
        if self.minutes() < DIVES && !lost && siege == 0 {
            return 0;
        }
        let ships = self.senses.foes.iter().filter(|f| f.kind.sails()).count();
        let mut marks = self.senses.marks.iter();
        let yard = marks.any(|m| m.kind == BuildingKind::Shipyard);
        if ships == 0 && !yard {
            return 0;
        }
        let there = self.senses.men.iter().map(|m| m.kind);
        let making = self.senses.houses.iter().filter_map(|h| h.b.making);
        let queue = &view.sides.side[self.owner as usize].queue;
        let all = there.chain(making).chain(queue.iter().copied());
        let wanted = if siege > 0 {
            (siege + 1).clamp(PACK + 1, SWARM)
        } else {
            (PACK + ships / 3).min(MOST)
        };
        wanted.saturating_sub(all.filter(|k| is_sub(*k)).count())
    }

    /// It has the planes and the army for a carrier, and none yet. It saves for it then.
    pub fn carrier_wanted(&self, view: &View) -> bool {
        let home = self.senses.home;
        let there = self.senses.nearest_mark(home);
        self.traits.answers
            && self.sea.across
            && !self.war.alarmed
            && !self.is_blocked()
            && self.minutes() > FLIES
            && self.economy.spent[1] > RICH * carrier().def().cost.money as f32
            // From nearer it would save them nothing.
            && there.is_some_and(|m| m.at.distance(home) * SAVES > APART)
            && self.senses.men.iter().filter(|m| strikes(m)).count() >= WINGS
            && self.missing(view, carrier(), 1) > 0
    }

    /// One look at the ships that are not part of the fleet.
    pub fn dive(&mut self, view: &View, orders: &mut Orders) {
        let tick = self.senses.tick;
        if tick < self.navy.due || view.sea.0.map.is_closed() {
            return;
        }
        self.navy.due = tick + LOOKS;
        let place = self.waters(view);
        self.count_boats(place.map_or(self.senses.home, |p| p.0));
        if let Some(place) = self.haunted().filter(|_| tick >= self.sea.defends) {
            self.search(place, orders);
        }
        let all = self.senses.men.iter();
        let special = all.filter(|m| is_sub(m.kind) || is_carrier(m.kind));
        let (subs, ships): (Vec<Man>, Vec<Man>) = special.copied().partition(|m| is_sub(m.kind));
        if subs.is_empty() && ships.is_empty() {
            return;
        }
        let Some((slip, waters)) = place else {
            return;
        };
        let out = (slip - self.senses.home).normalize_or(Vec2::X) * OFF;
        let port = water_near(&view.sea.0.map, slip + out, Some(waters), OFF);
        let port = port.unwrap_or(slip);
        // The small ones stay where they are while the others search.
        if self.haunted().is_none() {
            self.prowl(view, &subs, (port, waters), orders);
        }
        if let Some(ship) = ships.first() {
            self.carry(view, ship, (port, waters), orders);
        }
    }

    /// Submarines go for the nearest and dearest ship, or wait where some will come by: before a harbour, or else
    /// before the coast of the enemy.
    fn prowl(&self, view: &View, subs: &[Man], home: (Vec2, u32), orders: &mut Orders) {
        let (port, waters) = home;
        let sea: &NavMap = &view.sea.0.map;
        let tick = self.senses.tick;
        if subs.is_empty() || tick < self.sea.defends {
            return;
        }
        let middle = subs.iter().map(|m| m.at).sum::<Vec2>() / subs.len() as f32;
        let health = |m: &Man| m.health * m.kind.def().health as f32;
        let health: f32 = subs.iter().map(health).sum();
        let deep = Armor::Pressure as usize;
        let safe = |p: Vec2| {
            let ships = self.senses.enemy_near(p, HEARD, false).bite[deep];
            let above = self.senses.enemy_near(p, HEARD, true).bite[deep];
            (ships + above) * EXPOSED < health * 0.8
        };
        let score = |f: &Foe| {
            let money = f.kind.def().cost.money as f32;
            (100.0 + money) / (600.0 + f.at.distance(middle))
        };
        let foes = self.senses.foes.iter().filter(|f| f.kind.sails());
        let near = foes.filter(|f| sea.region(f.at) == Some(waters) && safe(f.at));
        let prey = near.max_by(|a, b| score(a).total_cmp(&score(b)));
        if let Some(prey) = prey {
            let target = Target::Unit(prey.id);
            let units = subs.iter().filter(|m| m.prey != Some(target));
            let units: Vec<Entity> = units.map(|m| m.id).collect();
            // Of the others it only knows where they were.
            let command = if tick - prey.tick < 100 {
                Command::Attack { units, target }
            } else {
                Command::Go {
                    units,
                    goal: prey.at,
                    mode: Mode::Attack,
                }
            };
            if !matches!(&command, Command::Attack { units, .. } if units.is_empty()) {
                orders.push(command);
            }
            return;
        }
        let harbours = self.senses.marks.iter().filter(|m| {
            use BuildingKind::*;
            matches!(m.kind, Shipyard | OilRig)
        });
        let places = harbours.filter_map(|m| water_near(sea, m.at, Some(waters), 700.0));
        let far = |p: &Vec2| p.distance_squared(middle);
        let harbour = places
            .filter(|p| safe(*p))
            .min_by(|a, b| far(a).total_cmp(&far(b)));
        let coast = || {
            let near = self.senses.nearest_mark(port).map(|m| m.at);
            let near = near.or_else(|| self.suspect())?;
            water_near(sea, near, Some(waters), 1200.0).filter(|p| safe(*p))
        };
        let wait = harbour.or_else(coast);
        let wait = wait.filter(|_| subs.len() >= PACK).unwrap_or(port);
        let away = subs
            .iter()
            .filter(|m| m.rests && !m.fights && m.at.distance(wait) > 300.0);
        let units: Vec<Entity> = away.map(|m| m.id).collect();
        if !units.is_empty() {
            orders.push(Command::Go {
                units,
                goal: wait,
                mode: Mode::Attack,
            });
        }
    }

    /// The carrier waits between the two shores, out of reach, and planes come to live on it.
    fn carry(&mut self, view: &View, ship: &Man, home: (Vec2, u32), orders: &mut Orders) {
        let (port, waters) = home;
        let sea: &NavMap = &view.sea.0.map;
        let hull = Armor::Hull as usize;
        let health = ship.health * ship.kind.def().health as f32;
        let safe = |p: Vec2| {
            let below = self.senses.enemy_near(p, AROUND, false).bite[hull];
            let above = self.senses.enemy_near(p, AROUND, true).bite[hull];
            (below + above) * EXPOSED < health * 0.4
        };
        let there = self.senses.nearest_mark(port).map(|m| m.at);
        let there = there.or_else(|| self.suspect());
        let flees = ship.health < HURT || !safe(ship.at);
        let place = there.filter(|_| !flees).and_then(|there| {
            let steps = (1..=8).rev().map(|i| port.lerp(there, i as f32 / 10.0));
            let near = steps.filter_map(|p| water_near(sea, p, Some(waters), 400.0));
            near.filter(|p| p.distance(there) > APART)
                .find(|p| safe(*p))
        });
        let place = place.unwrap_or(port);
        let old = self.navy.station.filter(|p| p.distance(place) < 400.0);
        let place = old.unwrap_or(place);
        let lies = ship.at.distance(place) < 300.0;
        if old.is_none() || (ship.rests && !lies) {
            self.navy.station = Some(place);
            orders.push(Command::Go {
                units: vec![ship.id],
                goal: place,
                mode: Mode::Move,
            });
            return;
        }
        // It is only worth it when it saves the planes much of the way.
        let home = self.senses.home;
        let nearer = |p: Vec2| place.distance(p) < SAVES * home.distance(p);
        if !lies || !there.is_some_and(nearer) {
            return;
        }
        let men = &self.senses.men;
        let aboard = men.iter().filter(|m| m.berth == Some(ship.id)).count();
        let ready = men
            .iter()
            .filter(|m| strikes(m) && m.berth.is_some_and(|b| b != ship.id));
        let ready = ready.filter(|m| m.prey.is_none() && m.height < 2.0);
        let units: Vec<Entity> = ready
            .take(SLOTS.saturating_sub(aboard))
            .map(|m| m.id)
            .collect();
        if !units.is_empty() {
            orders.push(Command::Home {
                units,
                near: Some(ship.id),
            });
        }
    }
}

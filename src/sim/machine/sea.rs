//! War at sea and across it. Where one cannot walk to the enemy, warships keep the coast and shell what stands near
//! it, and cargo ships take the army over.

use super::senses::Man;
use super::sites::{beside, home_region};
use super::war::{Plan, Squad};
use super::{Mind, Orders, View};
use crate::nav::NavMap;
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
/// Ticks after which those who are across set out without the others.
const PATIENCE: u32 = (200.0 * TICKS) as u32;
/// Warships that set out together at least.
const FLEET: usize = 5;

/// Units on their way over the water.
struct Landing {
    /// Where they get out.
    at: Vec2,
    units: Vec<Entity>,
    since: u32,
}

#[derive(Default)]
pub struct Planner {
    /// One cannot walk to where the enemy is, or probably is.
    pub across: bool,
    due: u32,
    landing: Option<Landing>,
    /// Money that has gone into warships.
    pub spent: f32,
    /// Where the warships are.
    fleet: Option<(Vec2, u32)>,
}

/// The nearest water of this part of the sea, looked for in steps of a few metres.
fn water_near(sea: &NavMap, p: Vec2, region: Option<u32>, reach: f32) -> Option<Vec2> {
    const STEP: f32 = 16.0;
    let rings = (reach / STEP) as i32;
    let first = sea.gap(p, region, reach as i32 + 1)? / STEP as i32;
    (first..=rings).find_map(|ring| {
        let count = (ring * 6).max(1);
        (0..count)
            .map(|i| i as f32 / count as f32 * std::f32::consts::TAU)
            .map(|angle| p + Vec2::from_angle(angle) * ring as f32 * STEP)
            .find(|p| {
                let here = sea.region(*p);
                here.is_some() && (region.is_none() || here == region)
            })
    })
}

impl Mind {
    /// The part of the sea its harbour is at.
    fn waters(&self, view: &View) -> Option<(Vec2, u32)> {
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
            let there = self.senses.nearest_mark(self.senses.home).map(|m| m.at);
            let there = there.or_else(|| self.suspect());
            // The ground under his buildings is not free, but the ground beside them is.
            self.sea.across = there.is_some_and(|p| beside(map, p, region).is_none());
        }
        let Some((port, waters)) = self.waters(view) else {
            return;
        };
        self.patrol(view, port, waters, orders);
        // Those who are on their way are not forgotten when he has nothing left there that is known.
        if self.sea.across || self.sea.landing.is_some() {
            self.land(view, port, waters, orders);
        }
    }

    /// Warships wait at home until there are enough of them, and go for what they can reach from the water.
    fn patrol(&mut self, view: &View, port: Vec2, waters: u32, orders: &mut Orders) {
        let tick = self.senses.tick;
        let ship = |m: &&Man| m.kind.sails() && m.kind.fights();
        let ships: Vec<Man> = self.senses.men.iter().filter(ship).copied().collect();
        if ships.is_empty() {
            return;
        }
        let mut mix = super::power::Mix::default();
        for s in &ships {
            mix.add(&super::power::Punch::of_unit(s.kind), s.health);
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
        } else if ships.len() >= FLEET {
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
            let way = Vec2::from_angle((i % 24) as f32 / 24.0 * std::f32::consts::TAU);
            let p = target + way * (130.0 + 120.0 * (i / 24) as f32);
            let p = beside(map, p, Some(ground))?;
            water_near(sea, p, Some(waters), 130.0)?;
            let foes = self.senses.enemy_near(p, 700.0, false).strength();
            // A few hundred metres from his houses they have time to get out.
            let far = (p.distance(target) - 400.0).abs();
            Some((foes / 1500.0 + far / 800.0, p))
        });
        let best = places.min_by(|a, b| a.0.total_cmp(&b.0));
        best.map(|b| b.1)
    }

    fn land(&mut self, view: &View, port: Vec2, waters: u32, orders: &mut Orders) {
        let tick = self.senses.tick;
        let owner = self.owner;
        let map = &*view.nav.map;
        if let Some(mut landing) = self.sea.landing.take() {
            let men = &self.senses.men;
            let inside = |id: &Entity| self.senses.aboard.contains(id);
            landing
                .units
                .retain(|id| men.iter().any(|m| m.id == *id) || inside(id));
            let shore = map.region(landing.at);
            let ashore: Vec<Entity> = men
                .iter()
                .filter(|m| landing.units.contains(&m.id))
                .filter(|m| map.region(m.at) == shore && m.at.distance(landing.at) < 700.0)
                .map(|m| m.id)
                .collect();
            let all = landing.units.len();
            // A cargo ship needs its time for a wide sea.
            let sail = port.distance(landing.at) / 16.0 * TICKS * 3.0;
            let late = tick - landing.since > PATIENCE + sail as u32;
            if ashore.len() * 5 >= all * 3 || late {
                if !ashore.is_empty() {
                    let goal = self.senses.nearest_mark(landing.at).map(|m| m.at);
                    let goal = goal.or_else(|| self.suspect()).unwrap_or(landing.at);
                    orders.push(Command::Go {
                        units: ashore.clone(),
                        goal,
                        mode: Mode::Attack,
                    });
                    self.war.squads.push(Squad::new(ashore, goal, tick));
                }
            } else {
                self.sea.landing = Some(landing);
            }
            return;
        }
        // Nobody leaves while the base is attacked.
        if self.war.alarmed {
            return;
        }
        // The ships that take them stand ready at the harbour, all but one, which goes on hauling.
        let ships: Vec<Entity> = self.senses.boats.clone();
        let ships = &ships[ships.len().min(1)..];
        let ships = &ships[..ships.len().min(SHIPS)];
        if ships.is_empty() {
            return;
        }
        let there = self.senses.nearest_mark(self.senses.home).map(|m| m.at);
        let Some(target) = there.or_else(|| self.suspect()) else {
            return;
        };
        let region = home_region(map, self.senses.home);
        let seats = SEATS * ships.len() as u32;
        let mut units: Vec<Entity> = Vec::new();
        let mut taken = 0;
        let mut mix = super::power::Mix::default();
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
                    mix.add(&super::power::Punch::of_unit(man.kind), man.health);
                }
            }
        }
        if taken * 10 < seats * 8 {
            return;
        }
        let Some(at) = self.beach(view, target, waters) else {
            return;
        };
        let foes = self.senses.enemy_near(at, 900.0, false);
        if mix.against(&foes) < self.traits.nerve {
            return;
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
        self.sea.landing = Some(Landing {
            at,
            units,
            since: tick,
        });
    }

    /// Those who wait for a ship or are on one have nothing else to do.
    pub fn at_sea(&self) -> &[Entity] {
        self.sea.landing.as_ref().map_or(&[], |l| &l.units)
    }

    /// Warships that make sense in these waters.
    pub fn is_warship(kind: UnitKind) -> bool {
        kind.def().domain == Domain::Water && kind.fights()
    }
}

impl Squad {
    fn new(units: Vec<Entity>, goal: Vec2, since: u32) -> Self {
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

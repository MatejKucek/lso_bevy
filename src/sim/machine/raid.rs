//! War about convoys (`crate::sim::convoy`). A few fast vehicles lie in wait where the enemy's goods come by, far from his
//! guns, and leave when somebody stronger comes. Others go where own convoys are shot at. All of it only happens in
//! matches with convoys.
//!
//! It knows of the convoys of others only what it has seen. Where it has seen none it guesses: between a producer and a
//! factory that it knows of something has to drive, and whoever trades does so over the nearest edge of the map.

use super::power::{Mix, Punch};
use super::senses::Foe;
use super::sites::{beside, home_region};
use super::war::{Plan, Squad};
use super::{Mind, Orders, View};
use crate::same::Same;
use crate::sim::buildings::{BuildingKind, Site};
use crate::sim::convoy::Rides;
use crate::sim::nation::regard::each;
use crate::sim::orders::Command;
use crate::sim::rounds::Target;
use crate::sim::travel::Mode;
use crate::sim::units::{TICKS, UnitKind};
use crate::sim::works::Job;
use bevy::math::Vec2;
use bevy::prelude::Entity;

/// Side of the squares in which it counts what it has seen, and ticks after which half of that is forgotten.
const CELL: f32 = 300.0;
const FADES: f32 = 180.0 * TICKS;
/// What a guess is worth, compared with a truck that was just seen, and how many of those count at most.
const GUESS: f32 = 0.5;
const MOST: f32 = 6.0;
/// How long a way has to be for somebody to lie in wait on it, and to be worth thinking about.
const WAY: [f32; 2] = [180.0, 3000.0];
/// Bunkers stay where they are, so it is enough to be that far from them.
const CLEAR: f32 = 380.0;
/// The trucks of the market come from the nearest edge of the map. They wait so far from it, on a way that is so long.
const INSIDE: f32 = 130.0;
const OPEN: [f32; 2] = [450.0, 1800.0];
/// What a way is worth on which it only supposes that something comes by.
const HOPE: f32 = 0.3;
/// Everybody knows where the oil is, so he probably has it brought from the best places around him: those so far away, as
/// good as this at least, looked at in steps of so many metres. There they wait at this part of the way.
const WELLS: [f32; 2] = [500.0, 1500.0];
const GUSHES: f32 = 1.5;
const STEPS: f32 = 125.0;
const OUTSIDE: [f32; 2] = [0.5, 0.85];
/// How far from the middle of the enemy they pass on the way to somewhere behind it.
const DETOUR: f32 = 1000.0;
/// How far from the straight way they keep, as a share of it.
const FLANK: f32 = 0.3;
/// Minute from which on it raids, those who go together and how fast they have to be.
const EARLY: f32 = 3.0;
const BAND: usize = 4;
const FAST: f32 = 24.0;
/// So many stay with the others at least, unless those are out as well.
const STAY: usize = 3;
/// Around a place this is what they have to fight there, and how much better they have to be to go there and to stay.
const FIELD: f32 = 550.0;
const SURE: f32 = 2.5;
const DARES: f32 = 1.1;
/// Whoever is not away stands around the headquarters and the barracks of the enemy, and four vehicles last for seconds there.
const CAMP: f32 = 750.0;
/// They only go to the front of his base when things that have cost so much have been seen around the own one. This is how
/// far to the side the front reaches (cosine).
const AWAY: f32 = 1700.0;
const GONE: f32 = 2500.0;
const AHEAD: f32 = 0.5;
/// Ticks they wait for somebody to come by, for which they do not come back when nobody has, and between two raids.
const LURKS: u32 = (50.0 * TICKS) as u32;
const DULL: u32 = (150.0 * TICKS) as u32;
const RESTS: u32 = (45.0 * TICKS) as u32;
/// It waits twice as long after each band that did not come back, so often at most.
const WARNED: u32 = 4;
/// Places at which one band waits, one after the other.
const PLACES: u8 = 4;
/// How far they go after somebody who does not come into range, and how near he is when they need not.
const CHASES: f32 = 700.0;
const REACH: f32 = 280.0;
/// An enemy this close to an own convoy is a danger to it, and so long those who guard a way stay after the last one.
const NEAR: f32 = 450.0;
const GUARDS: u32 = (60.0 * TICKS) as u32;
/// Those who guard a way at least, and how much better than the enemy they are to be.
const FEW: usize = 3;
/// How far out of the reach of warships a place has to be for that.
const SPARE: f32 = 100.0;
const ENOUGH: f32 = 4.0;
const TOO_FEW: f32 = 1.4;

#[derive(serde::Serialize)]
struct Sight {
    at: Vec2,
    heat: f32,
}

#[derive(Default, serde::Serialize)]
pub struct Planner {
    /// Somebody has convoys to go for.
    pub(super) on: bool,
    sights: Vec<Sight>,
    looked: u32,
    /// Places where nobody came by, and the tick up to which it does not go there.
    dull: Vec<(Vec2, u32)>,
    /// Tick from which on the next band leaves.
    due: u32,
    /// Bands that did not come back, one after the other.
    losses: u32,
    /// Places the bands have been to, by the number of their groups.
    been: [u8; 10],
    /// Bands that have left, and those that went to guard a way.
    pub raids: u32,
    pub watches: u32,
}

/// Something that carries goods.
fn is_prey(foe: &Foe) -> bool {
    foe.kind.hauls() && !foe.kind.is_person()
}

impl Mind {
    /// Remembers where the enemy's goods come by.
    pub(super) fn follow_goods(&mut self, view: &View) {
        let convoys = &view.convoys;
        let some = each(self.senses.enemies).any(|o| convoys.on[o as usize]);
        self.raid.on = some && !convoys.tame[self.owner as usize];
        if !self.raid.on {
            return;
        }
        let tick = self.senses.tick;
        let raid = &mut self.raid;
        let keep = 0.5f32.same_powf((tick - raid.looked) as f32 / FADES);
        raid.looked = tick;
        raid.dull.retain(|d| d.1 > tick);
        for sight in &mut raid.sights {
            sight.heat *= keep;
        }
        raid.sights.retain(|s| s.heat > 0.1);
        let foes = self.senses.foes.iter();
        for foe in
            foes.filter(|f| f.tick == tick && is_prey(f) && !f.kind.sails() && !f.kind.flies())
        {
            let cell = |p: Vec2| (p / CELL).as_ivec2();
            let there = raid.sights.iter_mut().find(|s| cell(s.at) == cell(foe.at));
            match there {
                Some(sight) => {
                    sight.at = sight.at.lerp(foe.at, 0.3);
                    sight.heat = (sight.heat + 0.3).min(MOST);
                }
                None => raid.sights.push(Sight {
                    at: foe.at,
                    heat: 1.0,
                }),
            }
        }
    }

    /// The best place for these to lie in wait.
    fn ambush(&self, view: &View, from: Vec2, mix: &Mix) -> Option<Vec2> {
        use BuildingKind::*;
        let map = &*view.nav.map;
        let region = home_region(map, from);
        let seen = self.raid.sights.iter().map(|s| (s.at, s.heat));
        let ashore = self.senses.marks.iter();
        let ashore = ashore.filter(|m| m.kind.def().site != Site::Water && !m.kind.is_wall());
        let gives = |k| matches!(k, SteelMill | Refinery | ChipFactory | TradeDepot);
        let guesses = ashore.clone().filter(|m| gives(m.kind)).filter_map(|m| {
            let takes = ashore.clone().filter(|t| {
                t.owner == m.owner && t.id != m.id && (t.kind.is_factory() || t.kind.stores())
            });
            let ways = takes.map(|t| (t.at.distance(m.at), t.at));
            let ways = ways.filter(|w| (WAY[0]..WAY[1]).contains(&w.0));
            let near = ways.min_by(|a, b| a.0.total_cmp(&b.0))?;
            // The longer the way, the further from his guns they can wait.
            Some(OUTSIDE.map(|part| (near.1.lerp(m.at, part), GUESS * (0.5 + near.0 / 1000.0))))
        });
        let guesses = guesses.flatten();
        let wells = self
            .den()
            .into_iter()
            .flat_map(|den| self.wells_of(view, den));
        let hopes = self.den().into_iter().flat_map(|middle| {
            let size = map.size();
            let edges = [
                (middle.x, Vec2::NEG_X),
                (size.x - middle.x, Vec2::X),
                (middle.y, Vec2::NEG_Y),
                (size.y - middle.y, Vec2::Y),
            ];
            let near = edges.iter().map(|e| e.0).fold(f32::MAX, f32::min);
            let open = edges.into_iter();
            let open = open.filter(move |e| e.0 < near * 1.4 && (OPEN[0]..OPEN[1]).contains(&e.0));
            open.map(move |(far, way)| (middle + way * (far - INSIDE), HOPE * near / far))
        });
        let good = seen
            .chain(guesses)
            .chain(wells)
            .chain(hopes)
            .filter(|(p, _)| {
                let dull = self.raid.dull.iter().any(|d| d.0.distance(*p) < CELL);
                !dull && mix.against(&self.senses.guards_at(*p, FIELD, CLEAR)) > SURE
            });
        // His army stands before his base, on the side from which he expects an attack, unless it is over here.
        let away = self.senses.money_near(self.senses.home, AWAY) > GONE;
        let den = self.den().filter(|_| !away);
        let front = |p: Vec2| {
            den.is_some_and(|den| {
                let (to_us, to_it) = (self.senses.home - den, p - den);
                to_it.length() < DETOUR * 1.3
                    && to_us.normalize().dot(to_it.normalize_or_zero()) > AHEAD
            })
        };
        let lives = self.camps();
        let near = |p: Vec2| lives.iter().any(|l| l.distance(p) < CAMP);
        let good = good.filter(|g| !front(g.0) && !near(g.0));
        let good = good.filter_map(|(p, heat)| {
            Some((heat / (1500.0 + p.distance(from)), beside(map, p, region)?))
        });
        good.max_by(|a, b| a.0.total_cmp(&b.0)).map(|g| g.1)
    }

    /// Where somebody who lives here probably has his oil brought from: the best place in each direction.
    fn wells_of(&self, view: &View, den: Vec2) -> Vec<(Vec2, f32)> {
        let terrain = &*view.land.terrain;
        if terrain.riches.is_even() {
            return Vec::new();
        }
        let mut best = [(0.0, Vec2::ZERO); 4];
        let steps = (WELLS[1] / STEPS) as i32;
        for (x, y) in (-steps..=steps).flat_map(|y| (-steps..=steps).map(move |x| (x, y))) {
            let d = Vec2::new(x as f32, y as f32) * STEPS;
            let (far, at) = (d.length(), den + d);
            let his = far < at.distance(self.senses.home) && (WELLS[0]..WELLS[1]).contains(&far);
            let oil = if his { terrain.oil(at) } else { 0.0 };
            let worth = oil / (1.0 + far / WELLS[1]);
            let side = usize::from(x < y) + 2 * usize::from(x < -y);
            if oil >= GUSHES && terrain.nature(at) > 0.0 && worth > best[side].0 {
                best[side] = (worth, at);
            }
        }
        let most = best.iter().map(|b| b.0).fold(0.0, f32::max);
        let best = best.into_iter().filter(|b| b.0 > 0.0);
        best.map(|(worth, at)| (den.lerp(at, OUTSIDE[1]), GUESS * worth / most))
            .collect()
    }

    /// The middle of what it knows of the nearest enemy, or where he probably lives.
    fn den(&self) -> Option<Vec2> {
        let near = self.senses.nearest_ashore(self.senses.home);
        let Some(owner) = near.map(|m| m.owner) else {
            return self.suspect();
        };
        let marks = self.senses.marks.iter();
        let his = marks.filter(|m| m.owner == owner && m.kind.def().site != Site::Water);
        let his: Vec<Vec2> = his.map(|m| m.at).collect();
        Some(his.iter().sum::<Vec2>() / his.len() as f32)
    }

    /// A place on the way there that keeps them away from the front of the enemy, if the straight way leads through it.
    fn detour(&self, view: &View, from: Vec2, goal: Vec2) -> Option<Vec2> {
        let den = self.den()?;
        let way = goal - from;
        let along = ((den - from).dot(way) / way.length_squared().max(1.0)).clamp(0.0, 1.0);
        let near = from + way * along;
        let map = &*view.nav.map;
        let side = way.normalize_or_zero().perp();
        let size = map.size();
        if along >= 1.0 || near.distance(den) > DETOUR * 0.7 || from.distance(den) < DETOUR {
            // Everybody keeps to his left, or they only meet those of the enemy, who come the same way.
            let place = from + way * 0.5 + side * way.length() * FLANK;
            let place = place.clamp(Vec2::splat(120.0), size - 120.0);
            let far = way.length() > DETOUR;
            return far.then(|| beside(map, place, home_region(map, from)))?;
        }
        // On the side of the goal, unless that is not on the map.
        let first = if (goal - den).dot(side) < 0.0 {
            -1.0
        } else {
            1.0
        };
        let places = [first, -first].map(|s| den + side * s * DETOUR);
        let place = places
            .into_iter()
            .find(|p| p.min(size - *p).min_element() > 60.0)?;
        beside(map, place, home_region(map, from))
    }

    /// Where the enemies live, as far as it knows, or else where one of them probably does.
    fn camps(&self) -> Vec<Vec2> {
        let marks = self.senses.marks.iter();
        let full = |k| matches!(k, BuildingKind::Headquarters | BuildingKind::Barracks);
        let known: Vec<Vec2> = marks.filter(|m| full(m.kind)).map(|m| m.at).collect();
        match known.is_empty() {
            true => self.suspect().into_iter().collect(),
            false => known,
        }
    }

    /// Sends a few fast ones to where goods come by.
    pub(super) fn raid(&mut self, view: &View, orders: &mut Orders) {
        let tick = self.senses.tick;
        let out = self.war.squads.iter().filter(|s| s.plan == Plan::Raid);
        if !self.raid.on
            || self.war.alarmed
            || tick < self.raid.due
            || self.minutes() < EARLY
            || out.count() >= self.traits.raids
        {
            return;
        }
        let light = Punch::of_unit(UnitKind::TRUCK).armor as usize;
        let mut free = self.ready();
        let stay = if self.armies().next().is_none() {
            STAY
        } else {
            0
        };
        if free.len() < BAND + stay {
            return;
        }
        free.retain(|i| {
            let m = &self.senses.men[*i];
            m.kind.def().speed >= FAST && m.health > 0.6 && Punch::of_unit(m.kind).bite[light] > 0.0
        });
        if free.len() < BAND {
            return;
        }
        let men = &self.senses.men;
        // The fastest, and of equals the first ones.
        let speed = |i: &usize| men[*i].kind.def().speed;
        free.sort_by(|a, b| speed(b).total_cmp(&speed(a)));
        free.truncate(BAND);
        let from = free.iter().map(|i| men[*i].at).sum::<Vec2>() / BAND as f32;
        let units: Vec<Entity> = free.iter().map(|i| men[*i].id).collect();
        let Some(goal) = self.ambush(view, from, &self.mix_of(&free)) else {
            self.raid.due = tick + RESTS / 3;
            return;
        };
        self.raid.due = tick + RESTS;
        self.raid.raids += 1;
        let around = self.detour(view, from, goal);
        self.send(units.clone(), goal, Plan::Raid, orders);
        // They stop for nobody on the way.
        let mode = Mode::Move;
        orders.push(Command::Go {
            units: units.clone(),
            goal: around.unwrap_or(goal),
            mode,
        });
        if around.is_some() {
            orders.push(Command::Later { units, goal, mode });
        }
        if let Some(squad) = self.war.squads.last() {
            self.raid.been[squad.number as usize] = 1;
        }
    }

    /// What a band does next. `men` are the numbers of those who are left, `middle` is where they are.
    pub(super) fn lurk(
        &mut self,
        view: &View,
        squad: &mut Squad,
        (men, middle): (&[usize], Vec2),
        orders: &mut Orders,
    ) {
        let tick = self.senses.tick;
        let own = |i: &usize| self.senses.men[*i];
        let fighting = men.iter().filter(|i| own(i).fights).count();
        let resting = men.iter().filter(|i| own(i).rests).count();
        let mix = self.mix_of(men);
        let units = squad.units.clone();
        let there = middle.distance(squad.goal) < 150.0;
        let stands = resting * 2 > men.len();
        // On the way they are gone before anybody has turned around.
        if (there || stands || fighting > 0) && self.outmatched(middle, &mix) {
            // They are fast, and there is nothing here to die for.
            self.raid.dull.push((squad.goal, tick + DULL));
            self.raid.losses = 0;
            self.withdraw(squad, orders);
            return;
        }
        let fresh =
            |f: &&Foe| is_prey(f) && !f.kind.sails() && !f.kind.flies() && tick - f.tick < 40;
        let prey = self.senses.foes.iter().filter(fresh);
        let prey = prey.map(|f| (f.at.distance(middle), f));
        let prey = prey.filter(|(far, f)| {
            *far < CHASES && mix.against(&self.senses.guards_at(f.at, FIELD, CLEAR)) > SURE
        });
        if let Some((far, foe)) = prey.min_by(|a, b| a.0.total_cmp(&b.0)) {
            squad.since = tick;
            let target = Target::Unit(foe.id);
            // Goods come before everybody else they could shoot at.
            if (far > REACH || fighting > 0) && men.iter().any(|i| own(i).prey != Some(target)) {
                orders.push(Command::Attack { units, target });
            }
            return;
        }
        if fighting > 0 {
            squad.since = tick;
            return;
        }
        if !there && !stands {
            squad.since = tick;
            return;
        }
        if !there && tick - squad.since < LURKS / 2 {
            // Back from a chase.
            let (goal, mode) = (squad.goal, Mode::Attack);
            orders.push(Command::Go { units, goal, mode });
            return;
        }
        if tick - squad.since < LURKS {
            return;
        }
        self.raid.dull.push((squad.goal, tick + DULL));
        let been = &mut self.raid.been[squad.number as usize];
        *been += 1;
        let next = (*been <= PLACES).then(|| self.ambush(view, middle, &mix));
        match next.flatten() {
            Some(goal) => {
                (squad.goal, squad.since) = (goal, tick);
                let mode = Mode::Attack;
                orders.push(Command::Go { units, goal, mode });
            }
            None => {
                self.raid.losses = 0;
                self.withdraw(squad, orders);
            }
        }
    }

    /// Nobody of a band is left.
    pub(super) fn lose_band(&mut self, goal: Vec2) {
        self.raid.dull.push((goal, self.senses.tick + 3 * DULL));
        let raid = &mut self.raid;
        raid.losses = (raid.losses + 1).min(WARNED);
        raid.due = raid.due.max(self.senses.tick + (RESTS << raid.losses));
    }

    fn outmatched(&self, middle: Vec2, mix: &Mix) -> bool {
        mix.against(&self.senses.guards_at(middle, FIELD, CLEAR)) < DARES
    }

    fn withdraw(&self, squad: &mut Squad, orders: &mut Orders) {
        squad.plan = Plan::Retreat;
        squad.since = self.senses.tick;
        orders.push(Command::Go {
            units: squad.units.clone(),
            goal: self.war.rally.unwrap_or(self.senses.home),
            mode: Mode::Move,
        });
    }

    /// Where own convoys are in danger, or were lost a moment ago, the newest first.
    fn robbers(&self, view: &View) -> Vec<Vec2> {
        let (me, tick) = (self.owner, self.senses.tick);
        let graves = view.convoys.graves.iter().chain(&view.market.graves).rev();
        let graves = graves.filter(|g| g.owner == me && tick.saturating_sub(g.tick) < GUARDS);
        let runs = view.convoys.runs.iter().map(|r| (r.owner, r.at));
        let runs = runs.chain(view.market.runs.iter().map(|r| (r.owner, r.at)));
        let runs: Vec<Vec2> = runs.filter(|r| r.0 == me).map(|r| r.1).collect();
        let foes = self.senses.foes.iter().filter(|f| {
            let ashore = !f.kind.flies() && !f.kind.sails();
            ashore && f.kind.is_soldier() && tick - f.tick < 100
        });
        let foes = foes.filter(|f| runs.iter().any(|r| r.distance(f.at) < NEAR));
        let mut places: Vec<Vec2> = Vec::new();
        // Where nobody can walk to it, ships and aircraft have done it, unless somebody has landed.
        let graves = graves.filter(|_| !self.sea.across);
        for at in foes.map(|f| f.at).chain(graves.map(|g| g.at)) {
            // Nobody on land can do anything about warships.
            let dry = self.senses.shelled(at) <= -SPARE;
            if dry && places.len() < 8 && places.iter().all(|p| p.distance(at) > NEAR) {
                places.push(at);
            }
        }
        places
    }

    /// Sends as many as it takes to where own convoys are shot at.
    pub(super) fn watch(&mut self, view: &View, orders: &mut Orders) {
        let owner = self.owner as usize;
        if !view.convoys.on[owner] || view.convoys.tame[owner] || self.war.alarmed {
            return;
        }
        let tick = self.senses.tick;
        let map = &*view.nav.map;
        for at in self.robbers(view) {
            let squads = &mut self.war.squads;
            let near = squads
                .iter_mut()
                .find(|s| s.plan == Plan::Watch && s.goal.distance(at) < 600.0);
            if let Some(squad) = near {
                squad.since = tick;
                continue;
            }
            let out = squads.iter().filter(|s| s.plan == Plan::Watch).count();
            if out >= self.traits.watches {
                return;
            }
            let rally = self.war.rally.unwrap_or(self.senses.home);
            let goal = beside(map, at, home_region(map, rally));
            let Some(goal) = goal.filter(|g| g.distance(at) < NEAR) else {
                continue;
            };
            let foes = self.senses.guards_near(at, FIELD);
            let men = &self.senses.men;
            let mut free = self.ready();
            free.retain(|i| !men[*i].kind.is_person());
            let far = |i: &usize| men[*i].at.distance_squared(at);
            free.sort_by(|a, b| far(a).total_cmp(&far(b)));
            let mut mix = Mix::default();
            let mut units = Vec::new();
            for i in free {
                if units.len() >= FEW && mix.against(&foes) >= ENOUGH {
                    break;
                }
                mix.add(&Punch::of_unit(men[i].kind), men[i].health);
                units.push(men[i].id);
            }
            // Rather no convoys there for a while than to lose those as well.
            if units.len() >= FEW && mix.against(&foes) > TOO_FEW {
                self.raid.watches += 1;
                self.send(units, goal, Plan::Watch, orders);
            }
        }
    }

    /// What those who guard a way do next.
    pub(super) fn stand_guard(
        &mut self,
        squad: &mut Squad,
        (men, middle): (&[usize], Vec2),
        orders: &mut Orders,
    ) {
        let tick = self.senses.tick;
        let own = |i: &usize| self.senses.men[*i];
        if men.iter().any(|i| own(i).fights) {
            squad.since = tick;
            return;
        }
        let foes = self.senses.foes.iter().filter(|f| {
            let ashore = !f.kind.flies() && !f.kind.sails();
            ashore && f.kind.is_soldier() && tick - f.tick < 60 && f.at.distance(squad.goal) < 900.0
        });
        let mix = self.mix_of(men);
        let near = foes.map(|f| (f.at.distance(middle), f.at));
        let near = near.min_by(|a, b| a.0.total_cmp(&b.0));
        let beats = |p: Vec2| mix.against(&self.senses.guards_near(p, FIELD)) > TOO_FEW;
        if let Some((_, goal)) = near.filter(|n| beats(n.1)) {
            if men.iter().filter(|i| own(i).rests).count() * 2 > men.len() {
                let (units, mode) = (squad.units.clone(), Mode::Attack);
                orders.push(Command::Go { units, goal, mode });
            }
            squad.since = tick;
            return;
        }
        if tick - squad.since > GUARDS {
            self.withdraw(squad, orders);
        }
    }

    /// What it spends on having goods brought to each building. Its workers carry them for nothing when there is no money
    /// and none comes in, and when it is attacked its factories do not wait for a full load.
    pub(super) fn spend_on_convoys(&self, view: &View, orders: &mut Orders) {
        let owner = self.owner;
        if !view.convoys.on[owner as usize] {
            return;
        }
        let side = &view.sides.side[owner as usize];
        let broke = side.money < 20.0 && side.income[0] < 0.3;
        for house in &self.senses.houses {
            let factory = house.b.done && house.b.kind.is_factory();
            let rides = if broke {
                Rides::Never
            } else if self.war.alarmed && factory && side.money > 150.0 {
                Rides::Swift
            } else {
                Rides::Usual
            };
            if house.b.care.rides != rides {
                orders.push(Command::Works(Job::Convoys {
                    owner,
                    building: house.id,
                    rides,
                }));
            }
        }
    }

    /// The nearest thing that carries goods and is not guarded against those who fly.
    pub(super) fn easy_prey(&self, from: Vec2, safe: impl Fn(Vec2) -> bool) -> Option<Entity> {
        if !self.raid.on || self.traits.raids == 0 {
            return None;
        }
        let tick = self.senses.tick;
        let prey = self.senses.foes.iter();
        let prey = prey.filter(|f| is_prey(f) && !f.kind.flies() && tick - f.tick < 100);
        let prey = prey
            .filter(|f| safe(f.at))
            .map(|f| (f.at.distance(from), f.id));
        let near = prey.min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        near.map(|p| p.1)
    }
}

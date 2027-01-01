//! War on land. Whoever is free gathers in front of the base; when they are strong enough for the weakest place of the
//! enemy they go there together, and come back when it goes wrong. Whoever comes near the base is met by as many
//! as it takes, by those who are out as well if the others are too few. An ally in need gets help.

use super::power::{Mix, Punch};
use super::senses::{Man, Mark};
use super::sites::{beside, home_region};
use super::{Mind, Orders, View};
use crate::nav::NavMap;
use crate::same::{self, Same};
use crate::sim::buildings::BuildingKind;
use crate::sim::groups;
use crate::sim::nation::regard::each;
use crate::sim::orders::Command;
use crate::sim::travel::Mode;
use crate::sim::units::{TICKS, UnitKind};
use bevy::ecs::entity::EntityHashSet;
use bevy::math::Vec2;
use bevy::prelude::Entity;

/// An enemy this close to an own building is a danger.
const CLOSE: f32 = 750.0;
/// Around a place this is what one has to fight there.
const FIELD: f32 = 650.0;
/// Ticks after which it counts only half of what it once met.
const FORGETS: f32 = 200.0 * TICKS;
/// Ticks after which a place that lay open may be guarded as well as any other again, and the share of its fear that
/// is left even while it looks: somebody may come to help.
const STALE: f32 = 90.0 * TICKS;
const LURKS: f32 = 0.25;
/// Ticks between two scouts once it knows where an enemy is; twice as many after one who did not come back.
const LOOKS: u32 = (75.0 * TICKS) as u32;
/// So much better than those who come near the base are those who are sent against them: about two and a half times
/// as many. When it has no more than that it is alarmed, and below the second it calls back who is out.
const ENOUGH: f32 = 6.0;
const TOO_FEW: f32 = 1.5;
/// How far away vehicles and people are who still help to defend, and squads that are called back.
const HELPERS: f32 = 3000.0;
const ON_FOOT: f32 = 500.0;
/// Places near the base at which it fights at the same time.
const FRONTS: usize = 3;
/// How far away an ally may be who gets help.
const FRIENDS: f32 = 6000.0;
/// Ticks between two looks at where the free ones stand, and at where they should.
const MUSTERS: u32 = (20.0 * TICKS) as u32;
const MOVES: u32 = (60.0 * TICKS) as u32;
/// The same while warships shell that place, how far out of their reach the next one is, and how far from the base.
const FLEES: u32 = (10.0 * TICKS) as u32;
const SPARE: f32 = 150.0;
const BACK: f32 = 170.0;
/// How far in front of the base they gather, at least and at most.
const AHEAD: [f32; 2] = [230.0, 480.0];
/// How far behind a group its radar car stays, and how large a group has to be to get one.
const BEHIND: f32 = 220.0;
const LED: usize = 8;

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize)]
pub enum Plan {
    /// On its way to a place of the enemy, or fighting there.
    Attack,
    /// To an ally who is attacked.
    Aid,
    /// Lies in wait for goods of the enemy, or guards a way of own ones (`raid`).
    Raid,
    Watch,
    /// Back to the others.
    Retreat,
}

/// A place where an enemy may live.
#[derive(serde::Serialize)]
struct Guess {
    at: Vec2,
    /// Looks at it in a row in which nothing stood there; with two of them it is ruled out for a while.
    looks: u8,
    until: u32,
    /// Scouts that did not come back from there.
    lost: u32,
    sent: u32,
}

/// Units that have left together.
#[derive(serde::Serialize)]
pub struct Squad {
    pub number: u8,
    pub units: Vec<Entity>,
    pub plan: Plan,
    pub goal: Vec2,
    /// Tick in which it got its last order.
    pub(super) since: u32,
    /// It has come over the water and cannot walk home.
    pub(super) across: bool,
}

#[derive(Default, serde::Serialize)]
pub struct Planner {
    /// Somebody is at the base, and where.
    pub alarmed: bool,
    pub threat: Option<Vec2>,
    pub squads: Vec<Squad>,
    guesses: Vec<Guess>,
    /// Those who look for the enemy, and where they go.
    pub scouts: Vec<(Entity, Vec2)>,
    /// Tick from which on it sends the next one, once it knows where an enemy is.
    looks: u32,
    /// Where those who defend went lately, and the tick of the order.
    met: Vec<(Vec2, u32)>,
    /// Where an ally needs help.
    pub call: Option<Vec2>,
    /// Where the free ones gather, and the ticks from which on it looks at that again, and at who is not there.
    pub rally: Option<Vec2>,
    pub(super) moves: u32,
    musters: u32,
    /// The place is a new one, and nobody has gone there yet.
    moved: bool,
    /// Damaged vehicles that are being repaired, and since when.
    pub(super) patients: Vec<(Entity, u32)>,
    /// The most it has met in one place, which is forgotten slowly. It expects as much wherever it has not looked.
    fear: Mix,
    /// How it would end if those who are free attacked now.
    odds: f32,
    /// Everybody who is in a squad, looks around, crosses the sea, is about to jump or sits in a trench.
    #[serde(serialize_with = "crate::sim::sums::sorted")]
    pub(super) taken: EntityHashSet,
}

impl Mind {
    /// What it is about, for the log of a match.
    pub fn report(&self) -> String {
        let free = self.free().len();
        let squads: Vec<String> = self
            .war
            .squads
            .iter()
            .map(|s| {
                let from = if s.across { " from the sea" } else { "" };
                format!("{} {:?} at {:.0}{from}", s.units.len(), s.plan, s.goal)
            })
            .collect();
        let afloat = self.at_sea().count();
        let men = &self.senses.men;
        let count = |is: fn(UnitKind) -> bool| men.iter().filter(|m| is(m.kind)).count();
        format!(
            "free {free}, fear {:.0}, foes {}, marks {}, alarmed {}, odds {:.2}, crossing {afloat}, walls {}, in trenches {}, \
             submarines {}, carriers {}, drops {}, raids {}, guards of ways {}, squads: {}",
            self.war.fear.strength(),
            self.senses.foes.len(),
            self.senses.marks.len(),
            self.war.alarmed,
            self.war.odds,
            self.senses.walls.len(),
            self.forts.posted.len(),
            count(super::navy::is_sub),
            count(super::navy::is_carrier),
            self.drops.made,
            self.raid.raids,
            self.raid.watches,
            squads.join("; "),
        )
    }

    /// One look at the war.
    pub fn command(&mut self, view: &View, orders: &mut Orders) {
        if self.war.rally.is_none() {
            self.war.fear = super::production::stranger();
        }
        let mut fear = Mix::default();
        fear.join(
            &self.war.fear,
            0.5f32.same_powf(self.traits.every as f32 / FORGETS),
        );
        self.war.fear = fear;
        if self.is_at_peace(view) {
            self.come_home(orders);
        }
        self.count_taken();
        self.gather(view, orders);
        self.scout(view, orders);
        self.follow_goods(view);
        self.lead(view, orders);
        self.spot(view, orders);
        self.defend(orders);
        self.watch(view, orders);
        self.aid(view, orders);
        self.raid(view, orders);
        self.attack(view, orders);
        self.muster(view, orders);
    }

    /// Remembers who has something to do, before anybody is chosen for something else.
    fn count_taken(&mut self) {
        let mut taken = std::mem::take(&mut self.war.taken);
        taken.clear();
        for squad in &self.war.squads {
            taken.extend(squad.units.iter().copied());
        }
        taken.extend(self.war.scouts.iter().map(|s| s.0));
        taken.extend(self.war.patients.iter().map(|p| p.0));
        taken.extend(self.at_sea());
        taken.extend(self.jumpers());
        taken.extend(self.forts.posted.iter().map(|p| p.0));
        self.war.taken = taken;
    }

    /// Those who fight on land and belong to nobody. Engineers have other things to do.
    pub(super) fn free(&self) -> Vec<usize> {
        let taken = &self.war.taken;
        let men = self.senses.men.iter().enumerate();
        men.filter(|(_, m)| {
            m.kind.fights() && m.kind.walks() && !m.kind.def().repairs && !taken.contains(&m.id)
        })
        .map(|(i, _)| i)
        .collect()
    }

    /// The factories send everybody to the same place in front of the base. It moves when the base has grown over it,
    /// when the enemy turns out to be somewhere else, or when warships shell it.
    pub(super) fn gather(&mut self, view: &View, orders: &mut Orders) {
        let tick = self.senses.tick;
        let old = self.war.rally;
        let shelled = old.is_some_and(|old| self.senses.shelled(old) > 0.0);
        let early = if shelled { MOVES - FLEES } else { 0 };
        if old.is_some() && (tick + early < self.war.moves || self.war.threat.is_some()) {
            return;
        }
        self.war.moves = tick + MOVES;
        let front = self.front(view);
        let map = &*view.nav.map;
        let home = self.senses.home;
        // Rigs and mills far out do not count, and those who keep watch stand between it and the enemy anyway.
        let whole = self.senses.houses.iter().map(|h| h.b);
        let whole = whole.filter(|b| b.kind.def().weapon.def().range == 0.0);
        let near = whole.filter(|b| b.at.distance(home) < 420.0);
        let edge = near.map(|b| (b.at - home).dot(front) + b.kind.def().half.max_element());
        let edge = edge.fold(0.0, f32::max);
        // With the sea before it that would be the shore, where warships reach them.
        let most = AHEAD[usize::from(!self.sea.across)];
        let place = home + front * (edge + 60.0).clamp(AHEAD[0], most);
        let at = map.nearest_free(place, home_region(map, home), 200);
        let mut at = at.unwrap_or(place);
        if self.senses.shelled(at) > -SPARE {
            at = self.sheltered(map, front).unwrap_or(at);
        }
        if old.is_some_and(|old| old.distance(at) < 150.0) {
            return;
        }
        self.war.rally = Some(at);
        self.war.moved = old.is_some();
        orders.push(Command::Rally {
            owner: self.owner,
            building: None,
            at,
        });
    }

    /// Behind the base, no farther than it takes to be out of the reach of warships. Those who wait there can do
    /// nothing about them, and would be shot one after the other.
    fn sheltered(&self, map: &NavMap, front: Vec2) -> Option<Vec2> {
        let home = self.senses.home;
        let region = home_region(map, home);
        let turns = [0.0, 0.7, -0.7].map(same::from_angle);
        let places = (1..=5).flat_map(|i| turns.map(|t| home - front.rotate(t) * BACK * i as f32));
        let places = places.filter(|p| p.cmpgt(Vec2::ZERO).all() && p.cmplt(map.size()).all());
        let places = places.filter_map(|p| map.nearest_free(p, region, 60));
        let deep = places.map(|p| (self.senses.shelled(p).max(-SPARE), p));
        // Of equals the first one, which is the nearest.
        deep.min_by(|a, b| a.0.total_cmp(&b.0)).map(|p| p.1)
    }

    /// Vehicles that are free and stand about somewhere else go to where the others gather. People are slow, and
    /// whoever stands somewhere in the base keeps watch there, unless warships shell him.
    pub(super) fn muster(&mut self, view: &View, orders: &mut Orders) {
        let tick = self.senses.tick;
        let Some(rally) = self.war.rally else { return };
        if self.war.threat.is_some() || (tick < self.war.musters && !self.war.moved) {
            return;
        }
        self.war.musters = tick + MUSTERS;
        let near = if self.war.moved { 100.0 } else { 300.0 };
        self.war.moved = false;
        let map = &*view.nav.map;
        let region = map.region(rally);
        let free = self.free();
        let free = free.iter().map(|i| &self.senses.men[*i]);
        let safe = self.senses.shelled(rally) <= 0.0;
        let goes = |m: &Man| !m.kind.is_person() || (safe && self.senses.shelled(m.at) > 0.0);
        let away = free.filter(|m| m.rests && !m.fights && goes(m) && m.at.distance(rally) > near);
        // The others cannot walk there.
        let units: Vec<Entity> = away
            .filter(|m| map.region(m.at) == region)
            .map(|m| m.id)
            .collect();
        if !units.is_empty() {
            orders.push(Command::Go {
                units,
                goal: rally,
                mode: Mode::Move,
            });
        }
    }

    /// Where an enemy may have his base: opposite the own one, beside it, and between those. With many players all
    /// places are known from the map, and the nearest ones come first.
    fn guess(&self, view: &View) -> Vec<Guess> {
        let size = view.nav.map.size();
        let middle = size * 0.5;
        let out = self.home - middle;
        let turn = |degrees: f32| middle + same::from_angle(degrees.to_radians()).rotate(out);
        let mut all = vec![
            turn(180.0),
            middle + Vec2::new(-out.x, out.y),
            middle + Vec2::new(out.x, -out.y),
            turn(90.0),
            turn(-90.0),
            middle + Vec2::new(out.x, 0.0),
            middle + Vec2::new(0.0, out.y),
            middle - Vec2::new(out.x, 0.0),
            middle - Vec2::new(0.0, out.y),
        ];
        all.retain(|p| {
            let on_map = p.min(size - *p).min_element() > 150.0;
            on_map && p.distance(self.home) > 700.0
        });
        if !view.rules.seats.is_empty() {
            // Friends see their own places.
            let friends = view.relations.friends[self.owner as usize];
            let mut seats = view.rules.seats.clone();
            if let Some(regards) = &view.regards {
                // Everybody knows where everybody lives, and only some are enemies.
                let near = regards.wide() * 0.25;
                let foes = each(self.senses.enemies & regards.all).map(|o| regards.home(o));
                seats = foes.filter(|p| p.distance(self.home) < near).collect();
            }
            all = seats
                .into_iter()
                .filter(|p| view.vision.at(*p) & friends == 0)
                .collect();
            let far = |p: &Vec2| p.distance_squared(self.home);
            all.sort_by(|a, b| far(a).total_cmp(&far(b)));
        }
        let new = |at| Guess {
            at,
            looks: 0,
            until: 0,
            lost: 0,
            sent: 0,
        };
        all.into_iter().map(new).collect()
    }

    /// Looks whether anything stands where an enemy may live.
    fn rule_out(&mut self, view: &View) {
        let foes = self.senses.enemies;
        if view.regards.is_some() && self.envoy.foes != foes {
            self.envoy.foes = foes;
            self.war.guesses.clear();
        }
        if self.war.guesses.is_empty() {
            self.war.guesses = self.guess(view);
        }
        let friends = view.relations.friends[self.owner as usize];
        let tick = self.senses.tick;
        for guess in &mut self.war.guesses {
            let marks = &self.senses.marks;
            let anybody = marks.iter().any(|m| m.at.distance(guess.at) < 500.0);
            if view.vision.at(guess.at) & friends != 0 && !anybody {
                guess.looks = guess.looks.saturating_add(1);
                if guess.looks > 1 {
                    guess.until = tick + (400.0 * TICKS) as u32;
                    guess.lost = 0;
                }
            } else {
                guess.looks = 0;
            }
        }
    }

    /// Where the enemy probably is, as long as it has not seen any of his buildings: where scouts were lost, or
    /// else where he may live.
    pub(super) fn suspect(&self) -> Option<Vec2> {
        let tick = self.senses.tick;
        let open = self.war.guesses.iter().filter(|g| g.until <= tick);
        // Of equals the first one, which is the likeliest.
        open.min_by_key(|g| std::cmp::Reverse(g.lost)).map(|g| g.at)
    }

    /// The next place to look for the enemy: where he may live, then wherever nobody has been for long.
    fn unknown(&mut self, view: &View, from: Vec2, flies: bool) -> Option<Vec2> {
        let map = &*view.nav.map;
        let region = home_region(map, self.senses.home);
        let tick = self.senses.tick;
        let reach = |p: Vec2| {
            if flies {
                Some(p)
            } else {
                beside(map, p, region)
            }
        };
        let open = self.war.guesses.iter_mut().filter(|g| g.until <= tick);
        let first = open.min_by_key(|g| g.sent);
        if let Some(guess) = first
            && let Some(at) = reach(guess.at)
        {
            guess.sent += 1;
            return Some(at);
        }
        // There is nobody to be found anywhere else.
        if view.regards.is_some() {
            return None;
        }
        let size = map.size();
        let friends = view.relations.friends[self.owner as usize];
        let places = (0..40).filter_map(|_| {
            let p = Vec2::new(self.chance(), self.chance()) * (size - 200.0) + 100.0;
            let news = view.vision.known_at(p) & friends == 0;
            let far = p.distance(from) + if news { 0.0 } else { size.x };
            Some((far, reach(p)?))
        });
        let places: Vec<(f32, Vec2)> = places.collect();
        let best = places.into_iter().min_by(|a, b| a.0.total_cmp(&b.0));
        best.map(|b| b.1)
    }

    /// Fast ones look where the enemy lives, and what he has.
    fn scout(&mut self, view: &View, orders: &mut Orders) {
        self.rule_out(view);
        let tick = self.senses.tick;
        let men = &self.senses.men;
        let guesses = &mut self.war.guesses;
        let looks = &mut self.war.looks;
        let mut back: Vec<Man> = Vec::new();
        self.war.scouts.retain(|(id, goal)| {
            let Some(man) = men.iter().find(|m| m.id == *id) else {
                let close = guesses.iter_mut().find(|g| g.at.distance(*goal) < 300.0);
                // Whoever is shot from the sea has not met anybody who lives there.
                let ashore = self.senses.shelled(*goal) <= 0.0;
                if let Some(guess) = close.filter(|_| ashore) {
                    guess.lost += 1;
                }
                *looks = (*looks).max(tick + 2 * LOOKS);
                return false;
            };
            let goes_on = !man.rests && man.at.distance(*goal) > 200.0;
            if !goes_on {
                back.push(*man);
            }
            goes_on
        });
        // Nobody stays where he has looked.
        for man in back {
            let units = vec![man.id];
            orders.push(if man.kind.flies() {
                Command::Home { units, near: None }
            } else {
                Command::Go {
                    units,
                    goal: self.war.rally.unwrap_or(self.senses.home),
                    mode: Mode::Move,
                }
            });
        }
        // As long as nobody has been found, two look; later one now and then.
        let known = self.senses.nearest_ashore(self.senses.home).is_some();
        let due = tick >= self.war.looks && !self.war.alarmed;
        let wanted = if known { usize::from(due) } else { 2 };
        if self.war.scouts.len() >= wanted {
            return;
        }
        // An aircraft is there and back before a car has set off.
        let free = self.free().into_iter().map(|i| self.senses.men[i]);
        let wings = self.senses.men.iter().copied();
        let wings = wings.filter(|m| m.kind.flies() && m.kind.fights() && m.prey.is_none());
        let scouts = &self.war.scouts;
        let fast = free.chain(wings).filter(|m| {
            m.kind.def().speed > 22.0 && !m.fights && scouts.iter().all(|s| s.0 != m.id)
        });
        let speed = |k: UnitKind| k.def().speed;
        // Whoever goes where an enemy is known to be may not come back, so that is for the cheapest.
        let man = if known {
            fast.min_by_key(|m| m.kind.def().cost.money)
        } else {
            fast.max_by(|a, b| speed(a.kind).total_cmp(&speed(b.kind)))
        };
        let Some(man) = man else { return };
        self.war.looks = self.war.looks.max(tick + LOOKS);
        // Those who are to jump somewhere want to know who is there.
        let map = &*view.nav.map;
        let region = home_region(map, self.senses.home);
        let walks = |p: &Vec2| beside(map, *p, region).is_some();
        let wish = self.drops.wish.filter(|p| man.kind.flies() || walks(p));
        let goal = wish.or_else(|| self.unknown(view, man.at, man.kind.flies()));
        if let Some(goal) = goal {
            self.war.scouts.push((man.id, goal));
            self.war.taken.insert(man.id);
            orders.push(Command::Go {
                units: vec![man.id],
                goal,
                mode: Mode::Move,
            });
        }
    }

    pub(super) fn mix_of(&self, units: &[usize]) -> Mix {
        let mut mix = Mix::default();
        for i in units {
            let man = &self.senses.men[*i];
            mix.add(&Punch::of_unit(man.kind), man.health);
        }
        mix
    }

    /// As many as it takes go for whoever comes near the base, at each place where somebody does, the nearest first.
    fn defend(&mut self, orders: &mut Orders) {
        let senses = &self.senses;
        let tick = senses.tick;
        let ground = senses
            .foes
            .iter()
            .filter(|f| !f.kind.flies() && !f.kind.sails());
        let near = |p: Vec2| {
            let far = senses.houses.iter().map(|h| h.b.at.distance(p));
            far.fold(f32::MAX, f32::min)
        };
        // Most of them are nowhere near the base, which is seen at once.
        let places = senses.houses.iter().map(|h| h.b.at);
        let low = places.clone().fold(Vec2::MAX, Vec2::min) - CLOSE;
        let high = places.fold(Vec2::MIN, Vec2::max) + CLOSE;
        let inside = |p: Vec2| p.cmpge(low).all() && p.cmple(high).all();
        let fresh = ground.filter(|f| inside(f.at) && tick - f.tick < 200 && f.kind.is_soldier());
        let threats = fresh.map(|f| (near(f.at), f.at));
        let mut threats: Vec<(f32, Vec2)> = threats.filter(|(far, _)| *far < CLOSE).collect();
        threats.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut places: Vec<Vec2> = Vec::new();
        for (_, at) in threats {
            if places.len() < FRONTS && places.iter().all(|p| p.distance(at) > 500.0) {
                places.push(at);
            }
        }
        self.war.threat = places.first().copied();
        if places.is_empty() {
            self.war.alarmed = false;
            self.war.met.clear();
            return;
        }
        let mut free = self.free();
        // People are slow.
        free.retain(|i| {
            let man = &self.senses.men[*i];
            let reach = if man.kind.is_person() {
                ON_FOOT
            } else {
                HELPERS
            };
            places.iter().any(|p| p.distance(man.at) < reach)
        });
        let mut all = Mix::default();
        for at in &places {
            all.join(&self.senses.guards_near(*at, 400.0), 1.0);
        }
        let odds = self.mix_of(&free).against(&all);
        // A single car is no reason to stop building.
        self.war.alarmed = odds < ENOUGH;
        if odds < TOO_FEW {
            self.call_back(places[0], self.mix_of(&free), &all, orders);
        }
        self.war
            .met
            .retain(|(p, t)| tick - t <= 200 && places.iter().any(|at| at.distance(*p) <= 150.0));
        for at in places {
            let foes = self.senses.guards_near(at, 400.0);
            let men = &self.senses.men;
            let far = |i: &usize| men[*i].at.distance_squared(at);
            free.sort_by(|a, b| far(a).total_cmp(&far(b)));
            let mut mix = Mix::default();
            let mut units = Vec::new();
            free.retain(|i| {
                let man = &men[*i];
                if mix.against(&foes) >= ENOUGH {
                    return true;
                }
                mix.add(&Punch::of_unit(man.kind), man.health);
                // Until the next look nobody has anything else for them to do.
                self.war.taken.insert(man.id);
                if !man.fights {
                    units.push(man.id);
                }
                false
            });
            let told = self.war.met.iter().any(|(p, _)| p.distance(at) <= 150.0);
            if !told && !units.is_empty() {
                self.war.met.push((at, tick));
                orders.push(Command::Go {
                    units,
                    goal: at,
                    mode: Mode::Attack,
                });
            }
        }
    }

    /// Those who are out come home when the ones who are there are too few, the nearest first, until it is enough.
    /// They belong to the free ones from then on.
    fn call_back(&mut self, at: Vec2, mut mix: Mix, foes: &Mix, orders: &mut Orders) {
        let mut out: Vec<(f32, usize, Mix)> = Vec::new();
        for (number, squad) in self.war.squads.iter().enumerate() {
            // Who retreats comes anyway, and who is across the sea cannot.
            if squad.plan == Plan::Retreat || squad.across {
                continue;
            }
            let own: EntityHashSet = squad.units.iter().copied().collect();
            let men = self.senses.men.iter().enumerate();
            let men: Vec<usize> = men
                .filter(|(_, m)| own.contains(&m.id))
                .map(|(i, _)| i)
                .collect();
            if men.is_empty() {
                continue;
            }
            let men_at = |i: &usize| self.senses.men[*i].at;
            let far = (men.iter().map(men_at).sum::<Vec2>() / men.len() as f32).distance(at);
            let fighting = men.iter().filter(|i| self.senses.men[**i].fights).count();
            // Whoever turns his back in the middle of a fight far away only loses both.
            let bound = fighting * 3 >= men.len() && far > HELPERS * 0.5;
            if far < HELPERS && !bound {
                out.push((far, number, self.mix_of(&men)));
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, number, more) in out {
            if mix.against(foes) >= TOO_FEW {
                break;
            }
            mix.join(&more, 1.0);
            orders.push(Command::Go {
                units: std::mem::take(&mut self.war.squads[number].units),
                goal: at,
                mode: Mode::Attack,
            });
        }
        self.war.squads.retain(|s| !s.units.is_empty());
    }

    /// Helps an ally whose base is attacked, with half of those who are free at most.
    fn aid(&mut self, view: &View, orders: &mut Orders) {
        self.war.call = None;
        if self.war.threat.is_some() {
            return;
        }
        let map = &*view.nav.map;
        let mut least = Mix::default();
        least.add(&Punch::of_unit(UnitKind::TANK), 4.0);
        // Against a few he helps himself.
        let calls = self.senses.calls().into_iter().take(8).map(|at| {
            let foes = self.senses.guards_near(at, 500.0);
            (at, foes)
        });
        let mut calls = calls.filter(|(at, foes)| {
            foes.strength() > least.strength() && at.distance(self.senses.home) < FRIENDS
        });
        let Some((at, foes)) = calls.next() else {
            return;
        };
        self.war.call = Some(at);
        let helps = self.war.squads.iter().any(|s| s.plan == Plan::Aid);
        if helps || self.armies().count() >= 3 {
            return;
        }
        let rally = self.war.rally.unwrap_or(self.senses.home);
        let region = home_region(map, rally);
        if beside(map, at, region).is_none() {
            return;
        }
        let mut free = self.ready();
        let most = free.len() / 2;
        let far = |i: &usize| self.senses.men[*i].at.distance_squared(at);
        free.sort_by(|a, b| far(a).total_cmp(&far(b)));
        let mut mix = Mix::default();
        let mut units = Vec::new();
        for i in free.into_iter().take(most) {
            if mix.against(&foes) >= ENOUGH {
                break;
            }
            let man = &self.senses.men[i];
            mix.add(&Punch::of_unit(man.kind), man.health);
            units.push(man.id);
        }
        // With him they have to be able to do something about it.
        if mix.against(&foes) > 0.5 {
            self.send(units, at, Plan::Aid, orders);
        }
    }

    /// Squads that go to a place of the enemy or to an ally, or come from there.
    pub(super) fn armies(&self) -> impl Iterator<Item = &Squad> {
        let small = |s: &&Squad| !matches!(s.plan, Plan::Raid | Plan::Watch);
        self.war.squads.iter().filter(small)
    }

    /// Those among the free ones who can go far away and fight there.
    pub(super) fn ready(&self) -> Vec<usize> {
        let mut free = self.free();
        free.retain(|i| {
            let m = &self.senses.men[*i];
            m.kind.def().speed > 10.0 && m.health > 0.4 && !m.fights
        });
        free
    }

    /// Radar cars drive behind the largest groups, so that their artillery knows where the enemy is long before
    /// anybody sees him. Those who are left over wait where everybody gathers.
    fn spot(&self, view: &View, orders: &mut Orders) {
        let men = self.senses.men.iter();
        let mut cars: Vec<&Man> = men
            .filter(|m| m.kind == super::production::eyes())
            .collect();
        if cars.is_empty() {
            return;
        }
        let map = &*view.nav.map;
        let rally = self.war.rally.unwrap_or(self.senses.home);
        let mut groups: Vec<(usize, Vec2)> = Vec::new();
        for squad in &self.war.squads {
            if squad.plan != Plan::Attack || squad.across || squad.units.len() < LED {
                continue;
            }
            let own: EntityHashSet = squad.units.iter().copied().collect();
            let men = self.senses.men.iter().filter(|m| own.contains(&m.id));
            let middle = men.map(|m| m.at).sum::<Vec2>() / squad.units.len() as f32;
            let back = (middle - squad.goal).normalize_or_zero() * BEHIND;
            groups.push((squad.units.len(), middle + back));
        }
        groups.sort_by_key(|g| std::cmp::Reverse(g.0));
        let region = home_region(map, rally);
        let places = groups.iter().map(|g| (g.1, 80.0));
        for (place, near) in places.chain(std::iter::repeat((rally, 300.0))) {
            let far = |m: &&Man| m.at.distance_squared(place);
            let nearest = (0..cars.len()).min_by(|a, b| far(&cars[*a]).total_cmp(&far(&cars[*b])));
            let Some(i) = nearest else { break };
            let car = cars.swap_remove(i);
            if car.at.distance(place) > near {
                orders.push(Command::Go {
                    units: vec![car.id],
                    goal: map.nearest_free(place, region, 60).unwrap_or(rally),
                    mode: Mode::Move,
                });
            }
        }
    }

    /// Decides for those who are out what they do next.
    fn lead(&mut self, view: &View, orders: &mut Orders) {
        let tick = self.senses.tick;
        let rally = self.war.rally.unwrap_or(self.senses.home);
        let mut squads = std::mem::take(&mut self.war.squads);
        let mut middles = Vec::new();
        for squad in &mut squads {
            let men: Vec<usize> = {
                let all = self.senses.men.iter().enumerate();
                let own: EntityHashSet = squad.units.iter().copied().collect();
                all.filter(|(_, m)| own.contains(&m.id))
                    .map(|(i, _)| i)
                    .collect()
            };
            squad.units = men.iter().map(|i| self.senses.men[*i].id).collect();
            if men.is_empty() {
                middles.push(Vec2::ZERO);
                if squad.plan == Plan::Raid {
                    self.lose_band(squad.goal);
                }
                continue;
            }
            let count = men.len() as f32;
            let middle = men.iter().map(|i| self.senses.men[*i].at).sum::<Vec2>() / count;
            middles.push(middle);
            let fighting = men.iter().filter(|i| self.senses.men[**i].fights).count();
            let resting = men.iter().filter(|i| self.senses.men[**i].rests).count();
            if squad.plan == Plan::Retreat {
                if middle.distance(rally) < 250.0 || resting * 2 > men.len() {
                    squad.units.clear();
                }
                continue;
            }
            if squad.plan == Plan::Raid {
                self.lurk(view, squad, (&men, middle), orders);
                continue;
            }
            // Whoever else of ours is there helps.
            let around = self.senses.men.iter().enumerate();
            let around = around.filter(|(_, m)| {
                m.kind.fights() && m.kind.walks() && m.at.distance(middle) < FIELD
            });
            let around: Vec<usize> = around.map(|(i, _)| i).collect();
            let mix = self.mix_of(&around);
            let foes = self.senses.guards_near(middle, FIELD);
            if foes.strength() > self.war.fear.strength() {
                self.war.fear = foes;
            }
            let odds = mix.against(&foes);
            if odds < 0.45 && fighting > 0 && !squad.across {
                squad.plan = Plan::Retreat;
                squad.since = tick;
                orders.push(Command::Go {
                    units: squad.units.clone(),
                    goal: rally,
                    mode: Mode::Move,
                });
                continue;
            }
            if squad.plan == Plan::Watch {
                self.stand_guard(squad, (&men, middle), orders);
                continue;
            }
            if squad.plan == Plan::Aid {
                let call = self.war.call.filter(|c| c.distance(squad.goal) > 300.0);
                // From far away they may have shot the only one that could be seen from there.
                let there = middle.distance(squad.goal) < 250.0 || resting * 2 > men.len();
                let quiet = there && fighting == 0 && self.senses.is_quiet(squad.goal, FIELD);
                let (goal, mode) = match call {
                    Some(goal) if fighting * 3 < men.len() => (goal, Mode::Attack),
                    None if quiet => (rally, Mode::Move),
                    _ => continue,
                };
                if mode == Mode::Move {
                    squad.plan = Plan::Retreat;
                } else {
                    squad.goal = goal;
                }
                squad.since = tick;
                orders.push(Command::Go {
                    units: squad.units.clone(),
                    goal,
                    mode,
                });
                continue;
            }
            let stands = resting * 3 > men.len() * 2 && fighting * 4 < men.len();
            let near = |m: &super::senses::Mark| m.at.distance(squad.goal) < 60.0;
            let gone = !self.senses.marks.iter().any(near);
            let old = tick - squad.since > (30.0 * TICKS) as u32;
            if (stands || (gone && old && !self.senses.marks.is_empty()))
                && fighting * 3 < men.len()
            {
                let next = self.target(view, middle, &mix).map(|t| t.0);
                let next = next.or_else(|| {
                    let lost = self.senses.nearest_ashore(middle).is_none() && stands;
                    lost.then(|| self.unknown(view, middle, false)).flatten()
                });
                if next.is_none() && stands && old && view.regards.is_some() {
                    // Whoever lived there is beaten.
                    squad.plan = Plan::Retreat;
                    squad.since = tick;
                    orders.push(Command::Go {
                        units: squad.units.clone(),
                        goal: rally,
                        mode: Mode::Move,
                    });
                    continue;
                }
                if let Some(goal) = next {
                    squad.goal = goal;
                    squad.since = tick;
                    orders.push(Command::Go {
                        units: squad.units.clone(),
                        goal,
                        mode: Mode::Attack,
                    });
                }
            }
        }
        // Those who meet on the way to the same place go on as one.
        for b in (1..squads.len()).rev() {
            let meets = (0..b).find(|a| {
                let same =
                    squads[*a].plan == squads[b].plan && squads[*a].across == squads[b].across;
                same && middles[*a].distance(middles[b]) < 450.0
                    && !squads[*a].units.is_empty()
                    && !squads[b].units.is_empty()
            });
            if let Some(a) = meets {
                let units = std::mem::take(&mut squads[b].units);
                orders.push(Command::Group(groups::Job::Form {
                    owner: self.owner,
                    number: squads[a].number,
                    units: units.clone(),
                    add: true,
                }));
                orders.push(Command::Go {
                    units: units.clone(),
                    goal: squads[a].goal,
                    mode: if squads[a].plan == Plan::Retreat {
                        Mode::Move
                    } else {
                        Mode::Attack
                    },
                });
                squads[a].units.extend(units);
            }
        }
        squads.retain(|s| !s.units.is_empty());
        self.war.squads = squads;
    }

    /// What it has to fight at a place of the enemy: those who were seen there, or as many as it has met elsewhere,
    /// the longer ago the place lay open.
    pub(super) fn expected(&self, mark: &Mark) -> Mix {
        let there = self.senses.guards_near(mark.at, FIELD);
        let share = match mark.seen {
            0 => 1.0,
            seen => ((self.senses.tick - seen) as f32 / STALE).clamp(LURKS, 1.0),
        };
        let mut feared = Mix::default();
        feared.join(&self.war.fear, share);
        if there.strength() < feared.strength() {
            feared
        } else {
            there
        }
    }

    /// The place of the enemy that is worth the most for what it takes to get there, and how it would end.
    fn target(&self, view: &View, from: Vec2, mix: &Mix) -> Option<(Vec2, f32)> {
        let map = &*view.nav.map;
        let region = home_region(map, from);
        let marks = self.senses.marks.iter().filter(|m| !m.kind.is_wall());
        let mut near: Vec<_> = marks.map(|m| (m.at.distance(from), m)).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.iter()
            .take(24)
            .filter(|(_, m)| beside(map, m.at, region).is_some())
            .map(|(far, m)| {
                let odds = mix.against(&self.expected(m));
                let worth = match m.kind {
                    BuildingKind::Bunker | BuildingKind::SentryGun => 0.6,
                    BuildingKind::VehicleFactory | BuildingKind::AerialFactory => 1.5,
                    BuildingKind::MissileSilo => 2.0,
                    _ => 1.0,
                };
                (worth * odds.min(6.0) / (400.0 + far), m.at, odds)
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, at, odds)| (at, odds))
    }

    /// Sends those who have gathered, if they are strong enough.
    fn attack(&mut self, view: &View, orders: &mut Orders) {
        if self.war.alarmed || self.armies().count() >= 3 {
            return;
        }
        let free = self.ready();
        let least = if self.armies().next().is_none() {
            16
        } else {
            8
        };
        if free.len() < least {
            return;
        }
        let mix = self.mix_of(&free);
        let rally = self.war.rally.unwrap_or(self.senses.home);
        let goal = match self.target(view, rally, &mix) {
            Some((goal, odds)) => {
                self.war.odds = odds;
                // More of them follow those who are there already.
                let helps = self.armies().any(|s| s.goal.distance(goal) < 900.0);
                let nerve = self.traits.nerve * if helps { 0.5 } else { 1.0 };
                let full = free.len() > 80;
                (odds > nerve * nerve || full).then_some(goal)
            }
            // One group goes and looks where he probably is.
            None => {
                let mut there = super::production::stranger();
                there.join(&super::production::stranger(), self.minutes() / 8.0);
                if there.strength() < self.war.fear.strength() {
                    there = self.war.fear;
                }
                self.war.odds = mix.against(&there);
                let out: usize = self.war.squads.iter().map(|s| s.units.len()).sum();
                let looks = self.senses.marks.is_empty() && out * 2 < free.len();
                let sure = self.war.odds > self.traits.nerve || free.len() > 80;
                let map = &*view.nav.map;
                let region = home_region(map, rally);
                let walks = |p: &Vec2| beside(map, *p, region).is_some();
                (looks && sure)
                    .then(|| self.suspect())
                    .flatten()
                    .filter(walks)
            }
        };
        let Some(goal) = goal else { return };
        let units: Vec<Entity> = free.iter().map(|i| self.senses.men[*i].id).collect();
        self.send(units, goal, Plan::Attack, orders);
    }

    /// Lets these units leave together.
    pub(super) fn send(&mut self, units: Vec<Entity>, goal: Vec2, plan: Plan, orders: &mut Orders) {
        let used = |n: &u8| self.war.squads.iter().any(|s| s.number == *n);
        let number = (1..=9).find(|n| !used(n)).unwrap_or(1);
        let owner = self.owner;
        orders.push(Command::Group(groups::Job::Form {
            owner,
            number,
            units: units.clone(),
            add: false,
        }));
        orders.push(Command::Group(groups::Job::Together {
            owner,
            number,
            on: true,
        }));
        orders.push(Command::Go {
            units: units.clone(),
            goal,
            mode: Mode::Attack,
        });
        self.war.taken.extend(units.iter().copied());
        self.war.squads.push(Squad {
            number,
            units,
            plan,
            goal,
            since: self.senses.tick,
            across: false,
        });
    }
}

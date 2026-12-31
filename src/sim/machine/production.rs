//! What the factories make: units that do the most against what the enemy has been seen with, of the catalog or put
//! together for it.

use super::drops::lifter;
use super::forts::sapper;
use super::navy::{carrier, hunter, is_carrier};
use super::power::{Mix, Punch, Rates, USUALLY, price, value, worth};
use super::{Mind, Orders, View};
use crate::sim::buildings::BuildingKind;
use crate::sim::designs::{self, Design, Job};
use crate::sim::orders::Command;
use crate::sim::units::{Category, Chassis, Class, Domain, TICKS, UnitDef, UnitKind};
use crate::sim::weapons::{Armor, Weapon};

/// Ticks between two looks at what is worth making, and between two of its own designs.
const EVERY: u32 = (20.0 * TICKS) as u32;
const DRAWS: u32 = (75.0 * TICKS) as u32;
/// Kinds it makes at the same time.
const KINDS: usize = 3;
/// Chips that have to be there besides those a building site waits for, before it makes planes.
const SPARE: i32 = 8;
/// Designs of its own.
const DESIGNS: usize = 12;
/// Radar cars it wants, and the minute from which on.
const EYES: usize = 2;
const SEES: f32 = 6.0;
/// Share of the army's money for people, who only guard the base, and when they are needed at once.
const GUARDS: f32 = 0.12;
const MORE_GUARDS: f32 = 0.25;
/// Health of buildings for each point of health of the units it is up against: a base has to fall in the end.
const WALLS: f32 = 0.3;

/// What a unit is wanted for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Need {
    /// Vehicles against whatever is on the ground, and people for the base.
    Ground,
    People,
    /// Against aircraft.
    Sky,
    /// Aircraft against buildings: those that hover, and those that need a runway.
    Hover,
    Bomb,
    /// Warships.
    Ship,
    /// Planes against aircraft.
    Fight,
    /// Heavy bombers, which need a hangar.
    Heavy,
    /// Submarines, against ships.
    Deep,
}

#[derive(Default, serde::Serialize)]
pub struct Planner {
    /// The best kinds for each need, with their worth. The sum of each is 1.
    pub best: [Vec<(UnitKind, f32)>; 9],
    /// Share of what it makes that is against aircraft.
    sky: f32,
    /// What it has spent on people.
    guards: f32,
    own: Vec<UnitKind>,
    due: u32,
    draws: u32,
    turn: usize,
    /// A design it is thinking about, a bit further each time.
    sketch: Option<Sketch>,
}

/// The best way to arm one of these bodies against such an enemy, as far as it has got.
#[derive(serde::Serialize)]
struct Sketch {
    bodies: &'static [Chassis],
    enemy: Mix,
    body: usize,
    arm: usize,
    best: Option<(f32, Design)>,
}

/// Weapons that are tried in one go, each with every other one.
const ARMS: usize = 3;

/// What one meets when one has not met anybody yet: the army everybody starts with.
pub fn stranger() -> Mix {
    let mut mix = Mix::default();
    for (kind, count) in [
        (UnitKind::RIFLEMAN, 60.0),
        (UnitKind::TANK, 12.0),
        (UnitKind::IFV, 8.0),
        (UnitKind::CAR, 6.0),
    ] {
        mix.add(&Punch::of_unit(kind), count);
    }
    mix.add(&Punch::of_building(BuildingKind::Bunker), 4.0);
    mix
}

/// The car with a radar, which goes with the army.
pub fn eyes() -> UnitKind {
    static KIND: std::sync::OnceLock<UnitKind> = std::sync::OnceLock::new();
    *KIND.get_or_init(|| UnitKind::find(Chassis::Car, "Radar").expect("a radar car"))
}

/// A plane that can do nothing but fight other aircraft.
pub fn is_fighter(kind: UnitKind) -> bool {
    let bite = Punch::of_unit(kind).bite;
    let hurts = |armor: Armor| bite[armor as usize] > 0.0;
    kind.needs_runway() && hurts(Armor::Airframe) && !hurts(Armor::Structure)
}

/// One of those that are still wanted.
fn take(left: &mut usize, kind: UnitKind) -> Option<UnitKind> {
    let any = *left > 0;
    *left -= usize::from(any);
    any.then_some(kind)
}

impl Mind {
    /// Gives every factory that stands still something to do.
    pub fn produce(&mut self, view: &View, orders: &mut Orders) {
        let owner = self.owner;
        let side = &view.sides.side[owner as usize];
        if self.senses.tick >= self.production.due {
            self.production.due = self.senses.tick + EVERY;
            self.choose(view);
        } else if self.production.sketch.is_some() {
            self.draw(view, orders);
        }
        if let Some(quota) = self.envoy.quota(view.rules.limit(owner as usize))
            && self.senses.men.iter().filter(|m| m.kind.fights()).count() >= quota
            && !self.war.alarmed
        {
            return;
        }
        let first = self.economy.army_first(self.army_share());
        // Those who wait for a ship are no use until it is there.
        let mut spare = side.money as f32 - self.fare(view);
        if !first {
            spare -= self.economy.saves as f32;
        }
        let air = self.air_share(view);
        let fleet = self.fleet_share();
        // Fighters and heavy bombers take chips. The building that waits for them, such as the silo, comes first.
        let owed = self.owed()[2];
        let short = owed > 0 && self.in_stores()[2] < owed + SPARE;
        let mut blind = self.eyes_wanted(view);
        let mut sappers = self.sappers_wanted(view);
        let mut subs = self.subs_wanted(view);
        let mut lifters = self.lifters_wanted(view);
        let mut carriers = usize::from(self.carrier_wanted(view));
        // What the others may not spend, because a carrier is dear.
        let mut kept = carriers as f32 * carrier().def().cost.money as f32;
        let siege = self.is_blocked();
        let mut hunters = self.hunters_wanted(view);
        let ransom = self.ransom(view);
        kept += ransom;
        let jumps = self.wants_jumpers();
        for (house, category) in [
            (BuildingKind::AerialFactory, Category::Vtol),
            (BuildingKind::Shipyard, Category::Naval),
            (BuildingKind::VehicleFactory, Category::Vehicles),
            (BuildingKind::Barracks, Category::Infantry),
        ] {
            let works = self.senses.own(house).filter(|h| h.b.done);
            let free = works.filter(|h| h.b.making.is_none()).count();
            let queue = side.queue.iter();
            // Planes for which there is still a place. Bombers live only in hangars, which are left to them.
            let fields = || self.senses.own(house).map(|h| h.id);
            let room = |class| -> usize { fields().map(|f| view.fields.room_at(f, class)).sum() };
            let bombs = |k: &UnitKind| k.def().class == Class::Bomber;
            let mut hangars = room(Class::Bomber);
            let mut parking = room(Class::LightPlane);
            if self.has_bombers() {
                parking = parking.saturating_sub(hangars);
            } else {
                hangars = 0;
            }
            let waiting = queue.filter(|k| house.can_make(**k) && k.is_soldier());
            let waiting: Vec<UnitKind> = waiting.copied().collect();
            // A bomber that has no hangar yet keeps nobody else from being made.
            let heavy = waiting.iter().filter(|k| bombs(k)).count();
            let waits = waiting.len() - heavy.saturating_sub(hangars);
            hangars = hangars.saturating_sub(heavy);
            parking = parking.saturating_sub(waiting.len() - heavy);
            let mut fighters = if category == Category::Vtol {
                let coming = waiting.iter().filter(|k| is_fighter(**k)).count();
                self.fighters_wanted()
                    .saturating_sub(self.fighters() + coming)
            } else {
                0
            };
            if short {
                (fighters, hangars) = (0, 0);
            }
            // One more than can be begun at once, so that nobody stands still until the next look.
            for _ in waits..free {
                // Those of which it wants a certain number come first.
                let special = match category {
                    Category::Vehicles => take(&mut blind, eyes()),
                    Category::Infantry => take(&mut sappers, sapper()),
                    Category::Naval if hunters > 0 => take(&mut hunters, hunter()),
                    Category::Naval => take(&mut carriers, carrier()),
                    Category::Vtol if parking > 0 => take(&mut lifters, lifter()),
                    _ => None,
                };
                let need = match category {
                    _ if special.is_some() => Need::Ground,
                    Category::Naval if siege && subs == 0 => break,
                    Category::Naval if !siege && self.sea.spent > fleet * self.economy.spent[1] => {
                        break;
                    }
                    Category::Naval if subs > 0 => {
                        subs -= 1;
                        Need::Deep
                    }
                    Category::Naval => Need::Ship,
                    // People take up little room on a ship.
                    Category::Infantry => {
                        let urgent = self.war.alarmed || self.sea.across || jumps;
                        let share = if urgent { MORE_GUARDS } else { GUARDS };
                        if self.production.guards > share * self.economy.spent[1]
                            || !urgent && self.chance() >= 0.2
                        {
                            break;
                        }
                        Need::People
                    }
                    // Whoever has aircraft against him needs fighters, even if they are more than its share.
                    Category::Vtol
                        if fighters > 0
                            && parking > 0
                            && self.air.spent < 1.5 * air * self.economy.spent[1] =>
                    {
                        Need::Fight
                    }
                    Category::Vtol if self.air.spent > air * self.economy.spent[1] => break,
                    Category::Vtol if hangars > 0 && self.chance() < 0.5 => Need::Heavy,
                    Category::Vtol if parking > 0 && self.chance() < 0.7 => Need::Bomb,
                    Category::Vtol => Need::Hover,
                    _ if self.chance() < self.production.sky => Need::Sky,
                    _ => Need::Ground,
                };
                let cheap = self.cheap_sub().filter(|_| siege && need == Need::Deep);
                let Some(kind) = special.or(cheap).or_else(|| self.pick(need)) else {
                    break;
                };
                let cost = kind.def().cost.money as f32;
                // The army waits while the base is saving, unless there is enough for both.
                let left = if category == Category::Naval && siege {
                    side.money as f32
                } else if category == Category::Naval {
                    spare
                } else {
                    spare - kept
                };
                if left < cost {
                    break;
                }
                spare -= cost;
                if need == Need::Deep || kind == hunter() {
                    kept = (kept - ransom).max(0.0);
                }
                if kind == carrier() {
                    kept = 0.0;
                }
                match need {
                    _ if special.is_some() => parking -= usize::from(kind == lifter()),
                    Need::Fight => (fighters, parking) = (fighters - 1, parking - 1),
                    Need::Bomb => parking -= 1,
                    Need::Heavy => hangars -= 1,
                    _ => {}
                }
                orders.push(Command::Make {
                    owner,
                    kind,
                    count: 1,
                });
                self.economy.spent[1] += cost;
                if kind.flies() {
                    self.air.spent += cost;
                } else if kind.sails() {
                    self.sea.spent += cost;
                } else if kind.is_person() {
                    self.production.guards += cost;
                }
            }
        }
    }

    /// It has done the research for a heavy bomber.
    pub fn has_bombers(&self) -> bool {
        !self.production.best[Need::Heavy as usize].is_empty()
    }

    /// Radar cars that are missing.
    fn eyes_wanted(&self, view: &View) -> usize {
        if !self.traits.answers || self.minutes() < SEES {
            return 0;
        }
        self.missing(view, eyes(), EYES)
    }

    /// How many of a kind are missing to have so many: none, if it may not make them yet.
    pub(super) fn missing(&self, view: &View, kind: UnitKind, wanted: usize) -> usize {
        if view.nations.lacks_for(self.owner, kind).is_some() {
            return 0;
        }
        // Those it has, is making or has ordered.
        let making = self.senses.houses.iter().filter_map(|h| h.b.making);
        let there = self.senses.men.iter().map(|m| m.kind);
        let queue = view.sides.side[self.owner as usize].queue.iter().copied();
        let all = there.chain(making).chain(queue);
        wanted.saturating_sub(all.filter(|k| *k == kind).count())
    }

    /// Fighters it has or is making.
    fn fighters(&self) -> usize {
        let making = self.senses.houses.iter().filter_map(|h| h.b.making);
        let there = self.senses.men.iter().map(|m| m.kind);
        there.chain(making).filter(|k| is_fighter(*k)).count()
    }

    /// Fighters it takes against the aircraft it has met lately: two for three of them.
    pub fn fighters_wanted(&self) -> usize {
        if !self.traits.answers {
            return 0;
        }
        (self.senses.wings * 0.67).round().min(10.0) as usize
    }

    /// One of the best kinds, the better ones more often.
    fn pick(&mut self, need: Need) -> Option<UnitKind> {
        let mut dice = self.chance();
        let best = &self.production.best[need as usize];
        for (kind, share) in best {
            dice -= share;
            if dice <= 0.0 {
                return Some(*kind);
            }
        }
        best.first().map(|b| b.0)
    }

    /// What money and goods are worth to it now: what there is plenty of is cheap.
    pub fn rates(&self, view: &View) -> Rates {
        let side = &view.sides.side[self.owner as usize];
        let stock = self.in_stores();
        let mut rates = USUALLY;
        rates[0] *= (400.0 / (200.0 + side.money as f32)).clamp(0.2, 1.0);
        for (g, usual) in [200.0, 200.0, 60.0].into_iter().enumerate() {
            rates[g + 1] *= (1.6 - stock[g] as f32 / usual).clamp(0.4, 1.6);
        }
        rates[4] *= (1.5 - side.people as f32 / 100.0).clamp(0.4, 1.5);
        rates
    }

    /// Works out what is best against the enemy as it knows him.
    fn choose(&mut self, view: &View) {
        let mut enemy = stranger();
        if self.traits.answers {
            enemy.join(&self.senses.met, 3.0);
        }
        let air = Armor::Airframe as usize;
        let mut sky = Mix::default();
        sky.health[air] = enemy.health[air].max(1.0);
        sky.bite = enemy.bite;
        enemy.health[air] = 0.0;
        let ground: f32 = enemy.health.iter().sum();
        self.production.sky = (sky.health[air] * 2.0 / ground).clamp(0.05, 0.4);
        enemy.health[Armor::Structure as usize] += WALLS * ground;
        // Aircraft are for what stands, and everything that shoots back at them counts.
        let mut walls = Mix::default();
        walls.health[Armor::Structure as usize] = 1000.0;
        walls.health[Armor::Heavy as usize] = 200.0;
        walls.health[Armor::Infantry as usize] = 100.0;
        walls.bite = enemy.bite;
        let mut coast = Mix::default();
        coast.health[Armor::Hull as usize] = 600.0 + enemy.health[Armor::Hull as usize];
        // First of all the sea has to be its own.
        let own = !self.sea.across || !self.traits.answers || self.sea.odds > self.traits.nerve;
        coast.health[Armor::Structure as usize] = if own { 400.0 } else { 50.0 };
        coast.bite = enemy.bite;
        let mut hulls = Mix::default();
        hulls.health[Armor::Hull as usize] = 1000.0;
        hulls.health[Armor::Pressure as usize] = 200.0;
        hulls.bite = enemy.bite;
        let rates = self.rates(view);
        if self.traits.answers && self.senses.tick >= self.production.draws {
            self.production.draws = self.senses.tick + DRAWS;
            self.production.turn += 1;
            let flies = self.air_share(view) > 0.0;
            let (bodies, against): (&'static [Chassis], &Mix) = match self.production.turn % 3 {
                2 if flies => (&[Chassis::Vtol], &walls),
                0 if flies
                    && self.production.turn.is_multiple_of(6)
                    && self.has_bombers()
                    && self.senses.done(BuildingKind::Hangar) > 0 =>
                {
                    (&[Chassis::HeavyBomber, Chassis::StealthBomber], &walls)
                }
                0 if flies => (
                    &[
                        Chassis::LightAttack,
                        Chassis::StrikeJet,
                        Chassis::ArmoredAttack,
                        Chassis::Jet,
                    ],
                    &walls,
                ),
                _ => (
                    &[
                        Chassis::Car,
                        Chassis::Ifv,
                        Chassis::Tank,
                        Chassis::Autonomous,
                    ],
                    &enemy,
                ),
            };
            if self.production.own.len() < DESIGNS {
                self.production.sketch = Some(Sketch {
                    bodies,
                    enemy: *against,
                    body: 0,
                    arm: 0,
                    best: None,
                });
            }
        }
        let stock = self.in_stores();
        let planes: &[Category] = &[Category::TacticalAir, Category::HeavyAir];
        for (need, categories, enemy) in [
            (Need::Ground, &[Category::Vehicles] as &[_], &enemy),
            (Need::People, &[Category::Infantry], &enemy),
            (Need::Sky, &[Category::Vehicles], &sky),
            (Need::Hover, &[Category::Vtol], &walls),
            (Need::Bomb, planes, &walls),
            (Need::Ship, &[Category::Naval], &coast),
            (Need::Fight, planes, &sky),
            (Need::Heavy, planes, &walls),
            (Need::Deep, &[Category::Naval], &hulls),
        ] {
            let kinds = UnitKind::all().chain(self.production.own.iter().copied());
            let kinds = kinds.filter(|k| {
                let def = k.def();
                categories.contains(&def.category)
                    && (def.class == Class::Bomber) == (need == Need::Heavy)
                    && (need != Need::Fight || is_fighter(*k))
                    && k.fights()
                    && (def.domain == Domain::Deep) == (need == Need::Deep)
                    && !is_carrier(*k)
                    && def.chassis != Chassis::Worker
                    && !def.repairs
                    && view.nations.lacks_for(self.owner, *k).is_none()
            });
            let mut worth: Vec<(UnitKind, f32)> = kinds
                .map(|k| (k, self.worth(k, enemy, &rates, stock[2])))
                .collect();
            worth.sort_by(|a, b| b.1.total_cmp(&a.1));
            worth.truncate(KINDS);
            // What is much worse than the best is not made at all.
            let best = worth.first().map_or(0.0, |w| w.1);
            worth.retain(|w| w.1 > best * 0.4);
            let sum: f32 = worth.iter().map(|w| w.1).sum();
            worth.iter_mut().for_each(|w| w.1 /= sum.max(1e-9));
            self.production.best[need as usize] = worth;
        }
    }

    fn worth(&self, kind: UnitKind, enemy: &Mix, rates: &Rates, chips: i32) -> f32 {
        let def = kind.def();
        // What takes chips is no use while there are none, and who cannot keep up comes too late.
        let scarce = if def.cost.goods[2] > chips { 0.3 } else { 1.0 };
        let slow = if kind.is_person() || kind.sails() || def.speed > 14.0 {
            1.0
        } else {
            0.4
        };
        value(kind, enemy, price(def, rates)) * scarce * slow
    }

    /// Goes on putting together a vehicle that is better against this enemy than those in the catalog.
    fn draw(&mut self, view: &View, orders: &mut Orders) {
        let rates = self.rates(view);
        let Some(mut sketch) = self.production.sketch.take() else {
            return;
        };
        let Some(&chassis) = sketch.bodies.get(sketch.body) else {
            if let Some((_, design)) = sketch.best {
                self.keep(design, orders);
            }
            return;
        };
        if view
            .nations
            .lacks_for_chassis(self.owner, chassis)
            .is_some()
        {
            sketch.body += 1;
            self.production.sketch = Some(sketch);
            return;
        }
        let all = designs::weapons(chassis).iter().copied();
        let arms: Vec<Weapon> = all.filter(|w| !w.is_manual()).collect();
        let room = Design::bare(chassis).room().0.min(4);
        // As many as there is room for, of one or two kinds.
        for first in arms.iter().skip(sketch.arm).take(ARMS) {
            for second in &arms {
                for count in 1..=room {
                    let mut design = Design::bare(chassis);
                    (0..count).for_each(|_| design.arm(*first));
                    (count..room).for_each(|_| design.arm(*second));
                    // Numbers of units are for ever, so only the best becomes one.
                    let def = UnitDef::of(&design, "");
                    if def.speed < 14.0 {
                        continue;
                    }
                    let worth = worth(&Punch::of(&def), &sketch.enemy, price(&def, &rates));
                    if sketch.best.as_ref().is_none_or(|b| worth > b.0) {
                        sketch.best = Some((worth, design));
                    }
                }
            }
        }
        sketch.arm += ARMS;
        if sketch.arm >= arms.len() {
            (sketch.body, sketch.arm) = (sketch.body + 1, 0);
        }
        self.production.sketch = Some(sketch);
    }

    fn keep(&mut self, design: Design, orders: &mut Orders) {
        let Some(kind) = UnitKind::own(&design) else {
            return;
        };
        if !self.production.own.contains(&kind) {
            self.production.own.push(kind);
            orders.push(Command::Design(Job::Keep {
                owner: self.owner,
                name: design.name(),
                design,
                instead: None,
            }));
        }
    }
}

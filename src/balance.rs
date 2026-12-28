//! `lso_bevy bench balance [words ...] [prices] [battles:600] [dice:1] [gap:2600]`: what each unit, each chassis and each
//! weapon is worth in battle, beside what it costs, and what the machine takes land units to be worth. With words only the
//! units whose name has one of them are listed; `prices` lists only what they cost; with `gap` there are only battles on
//! land, and they begin so far apart, as when one attacks the base of the other.
//!
//! Armies of random kinds fight each other. About half of each is the usual mix, so that every unit has others beside
//! it who cover its weak sides, as in a match. Then one worth for each kind is sought with which the sums of both
//! armies explain best how all the battles ended. Each battle tells something about all who took part in it, so this
//! needs far fewer of them than a duel for every pair.

use crate::game::presets;
use crate::sim::designs::Design;
use crate::sim::machine::power::{self, Mix, Punch, USUALLY};
use crate::sim::scenario::{Field, battle};
use crate::sim::units::{Category, Chassis, Domain, TICKS, UnitDef, UnitKind};
use crate::sim::weapons::{Weapon, layer};
use crate::sim::{HEALTH_UNIT, Health, Settings, Unit};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Seconds a battle lasts at most, and how fast two armies come closer to each other.
const SECONDS: u32 = 140;
const CLOSER: f32 = 20.0;
/// Metres between the fronts at the beginning.
const GAP: f32 = 740.0;
/// Kinds an army has beside the usual ones.
const GUESTS: usize = 3;
/// How sure we are before the first battle that a price is right: the usual error of its logarithm.
const DOUBT: f64 = 0.8;
/// What luck does to the result of a battle.
const LUCK: f64 = 0.35;

/// Above what `bill` writes.
const HEAD: &str = "money  men steel  oil chip  build";

type Army = Vec<(UnitKind, usize)>;

fn price(kind: UnitKind) -> f32 {
    power::price(kind.def(), &USUALLY)
}

/// Numbers from 0 to 1, always the same for the same seed.
struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }

    /// `x` or the whole number beside it, right in the mean.
    fn round(&mut self, x: f32) -> usize {
        (x + self.roll()) as usize
    }
}

/// A ready-made unit by its name.
fn ready(category: Category, name: &str) -> UnitKind {
    let mut all = presets::of(category).iter().copied();
    all.find(|k| k.def().name == name)
        .unwrap_or_else(|| panic!("no {name}"))
}

/// What everybody has on this field, and what an army there costs.
fn usual(field: Field) -> (Army, f32) {
    use Category::*;
    let ready = |category, name, count| (ready(category, name), count);
    let mut land = vec![
        (UnitKind::RIFLEMAN, 15),
        ready(Infantry, "Machine gunner", 3),
        ready(Infantry, "Anti-tank", 5),
        ready(Vehicles, "Scout car", 3),
        ready(Vehicles, "Radar car", 1),
        ready(Vehicles, "IFV", 3),
        ready(Vehicles, "Tank", 4),
        ready(Vehicles, "Howitzer", 1),
    ];
    match field {
        Field::Land => (land, 5000.0),
        Field::Air => {
            land.extend([
                ready(Infantry, "Anti-air", 4),
                ready(Vehicles, "Anti-air", 2),
                ready(Vtol, "Helicopter", 1),
                ready(TacticalAir, "Jet", 1),
            ]);
            (land, 7500.0)
        }
        Field::Sea => {
            let ships = vec![
                ready(Naval, "Corvette", 3),
                ready(Naval, "Destroyer", 2),
                ready(Naval, "Drone boat", 3),
                ready(Naval, "Submarine", 1),
            ];
            (ships, 10000.0)
        }
    }
}

fn worth(army: &Army) -> f32 {
    army.iter().map(|(k, n)| price(*k) * *n as f32).sum()
}

/// An army that costs about `budget`: a few kinds out of `guests`, and the usual mix for the rest.
fn army(field: Field, guests: &[UnitKind], budget: f32, dice: &mut Dice) -> Army {
    let mut army = Army::new();
    let mut left = budget;
    for _ in 0..GUESTS {
        let kind = guests[((dice.roll() * guests.len() as f32) as usize).min(guests.len() - 1)];
        let share = budget * (0.08 + 0.16 * dice.roll());
        let count = dice.round(share / price(kind)).max(1);
        // One that costs as much as the rest of the army would leave it without any help.
        if price(kind) * count as f32 > left - 0.3 * budget || army.iter().any(|k| k.0 == kind) {
            continue;
        }
        left -= price(kind) * count as f32;
        army.push((kind, count));
    }
    let (mix, _) = usual(field);
    let scale = left / worth(&mix);
    for (kind, count) in mix {
        // Not always the same mix, or nobody could tell what each kind in it does.
        let more = 0.5 + dice.roll();
        let count = dice.round(count as f32 * scale * more);
        match army.iter_mut().find(|k| k.0 == kind) {
            Some(k) => k.1 += count,
            None => army.push((kind, count)),
        }
    }
    army.retain(|k| k.1 > 0);
    army
}

/// How much more of what it began with the first army has left than the second, from -1 to 1. A drone that has thrown
/// itself on its target is lost as well: it has to be paid again.
fn fight(field: Field, armies: [&Army; 2], gap: f32, dice: u64) -> f32 {
    let settings = Settings {
        threads: 1,
        nav_threads: 1,
        repeatable: true,
        unit_limit: 0,
    };
    let mut sim = battle(field, armies.map(|a| a.as_slice()), gap, dice, settings);
    let start = armies.map(worth);
    let mut left = [1.0f32; 2];
    let most = SECONDS + ((gap - GAP).max(0.0) / CLOSER) as u32;
    for second in 1..=most {
        (0..TICKS as u32).for_each(|_| sim.step());
        if second % 5 > 0 {
            continue;
        }
        left = [0.0; 2];
        let mut units = sim.world.query::<(&Unit, &Health)>();
        for (unit, health) in units.iter(&sim.world) {
            let share = health.0 as f32 / (unit.kind.def().health as f32 * HEALTH_UNIT);
            let owner = unit.owner as usize;
            left[owner] += price(unit.kind) * share.clamp(0.0, 1.0) / start[owner];
        }
        if left[0].min(left[1]) < 0.12 {
            break;
        }
    }
    left[0] - left[1]
}

struct Case {
    field: Field,
    armies: [Army; 2],
}

fn fields(kind: UnitKind) -> &'static [Field] {
    let def = kind.def();
    match def.domain {
        Domain::Water | Domain::Deep => &[Field::Sea],
        Domain::Air => &[Field::Air],
        Domain::Land if def.hits & layer::GROUND == 0 => &[Field::Air],
        Domain::Land => &[Field::Land, Field::Air],
    }
}

/// Ready-made units, those of the catalog, and some with many weapons.
fn kinds() -> Vec<UnitKind> {
    let ready = Category::ALL.into_iter().flat_map(presets::of).copied();
    let mut all: Vec<UnitKind> = ready.collect();
    all.extend(UnitKind::all());
    // The same weapon as often as there is room for it.
    for (chassis, weapon, count) in [
        (Chassis::Tank, Weapon::RocketPods, 2),
        (Chassis::Ifv, Weapon::RocketPods, 4),
        (Chassis::Ifv, Weapon::Autocannon, 4),
        (Chassis::Ifv, Weapon::AntiTank, 4),
        (Chassis::Tank, Weapon::TankGun, 2),
        (Chassis::Car, Weapon::TankGun, 2),
        (Chassis::Destroyer, Weapon::AntiShip, 2),
        (Chassis::Vtol, Weapon::StrafeGun, 5),
        (Chassis::Vtol, Weapon::AirToGround, 5),
    ] {
        let mut design = Design::bare(chassis);
        (0..count).for_each(|_| design.arm(weapon));
        all.push(UnitKind::own(&design).expect("a design"));
    }
    let mut once = Vec::new();
    for kind in all {
        if !once.contains(&kind) {
            once.push(kind);
        }
    }
    once
}

/// Solves `a x = b` and gives the inverse of `a`, too, which is square and has no zeros on its diagonal.
fn solve(mut a: Vec<Vec<f64>>, b: &[f64]) -> (Vec<f64>, Vec<Vec<f64>>) {
    let n = b.len();
    for (i, row) in a.iter_mut().enumerate() {
        row.extend((0..n).map(|j| f64::from(u8::from(i == j))));
    }
    for i in 0..n {
        let pivot = a[i][i];
        a[i].iter_mut().for_each(|x| *x /= pivot);
        let row = a[i].clone();
        for (j, other) in a.iter_mut().enumerate() {
            let factor = other[i];
            if j != i && factor != 0.0 {
                other
                    .iter_mut()
                    .zip(&row)
                    .for_each(|(x, y)| *x -= factor * y);
            }
        }
    }
    let inverse: Vec<Vec<f64>> = a.into_iter().map(|row| row[n..].to_vec()).collect();
    let x = inverse
        .iter()
        .map(|row| row.iter().zip(b).map(|(x, y)| x * y).sum())
        .collect();
    (x, inverse)
}

/// What a price can be sought for, and what it is now.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Unit(UnitKind),
    Chassis(Chassis),
    Weapon(Weapon),
}

impl Part {
    fn price(self) -> f32 {
        let (money, people, goods) = match self {
            Part::Unit(kind) => return price(kind),
            Part::Chassis(c) => (c.def().cost.money, c.def().cost.people, c.def().cost.goods),
            Part::Weapon(w) => (w.def().money, 0, w.def().goods),
        };
        let bill = [money, goods[0], goods[1], goods[2], people];
        bill.iter()
            .zip(&USUALLY)
            .map(|(n, rate)| *n as f32 * rate)
            .sum()
    }

    /// The chassis and the weapons of a unit. What else is in it is taken to be worth its price.
    fn of(kind: UnitKind) -> Vec<Part> {
        let def = kind.def();
        let weapons = def.weapons.iter().filter(|w| **w != Weapon::None);
        std::iter::once(Part::Chassis(def.chassis))
            .chain(weapons.map(|w| Part::Weapon(*w)))
            .collect()
    }
}

/// For each part the logarithm of its worth divided by its price, and the error of that. The result of a battle is taken
/// to be `tanh(k ln(A / B))` with the worth of both armies, and `k` how decisive battles are on that field.
fn explain(
    parts: &[Part],
    of: impl Fn(UnitKind) -> Vec<Part>,
    cases: &[Case],
    results: &[f32],
) -> Vec<(f64, f64)> {
    let n = parts.len();
    let all = [Field::Land, Field::Air, Field::Sea];
    let index = |part: Part| parts.iter().position(|p| *p == part).expect("a known part");
    let mut x = vec![0.0f64; n + all.len()];
    x[n..].fill(1.5);
    let mut errors = Vec::new();
    for _ in 0..30 {
        let mut a = vec![vec![0.0; x.len()]; x.len()];
        let mut b = vec![0.0; x.len()];
        for i in 0..x.len() {
            let (doubt, usual) = if i < n { (DOUBT, 0.0) } else { (1.0, 1.5) };
            a[i][i] = 1.0 / (doubt * doubt);
            b[i] = (usual - x[i]) / (doubt * doubt);
        }
        for (case, result) in cases.iter().zip(results) {
            let mut slope: Vec<(usize, f64)> = Vec::new();
            let mut logs = [0.0; 2];
            for (side, army) in case.armies.iter().enumerate() {
                let mut sum = 0.0;
                let mut parts: Vec<(usize, f64)> = Vec::new();
                for (kind, count) in army {
                    let mut rest = price(*kind);
                    for part in of(*kind) {
                        let i = index(part);
                        rest -= part.price();
                        let worth = f64::from(part.price()) * *count as f64 * x[i].exp();
                        sum += worth;
                        parts.push((i, worth));
                    }
                    sum += f64::from(rest) * *count as f64;
                }
                logs[side] = sum.ln();
                let sign = if side == 0 { 1.0 } else { -1.0 };
                slope.extend(parts.iter().map(|(i, part)| (*i, sign * part / sum)));
            }
            let field = n + all.iter().position(|f| *f == case.field).unwrap();
            let (k, log) = (x[field], logs[0] - logs[1]);
            let guess = (k * log).tanh();
            let steep = 1.0 - guess * guess;
            slope.iter_mut().for_each(|s| s.1 *= k * steep);
            slope.push((field, log * steep));
            let miss = f64::from(*result) - guess;
            for (i, s) in &slope {
                b[*i] += s * miss / (LUCK * LUCK);
                for (j, t) in &slope {
                    a[*i][*j] += s * t / (LUCK * LUCK);
                }
            }
        }
        let (step, inverse) = solve(a, &b);
        x.iter_mut()
            .zip(&step)
            .for_each(|(x, s)| *x += s.clamp(-0.5, 0.5));
        errors = (0..n).map(|i| inverse[i][i].sqrt()).collect();
        x[n..].iter_mut().for_each(|k| *k = k.clamp(0.3, 6.0));
    }
    println!(
        "how decisive on land, with aircraft, at sea: {:.2?}",
        &x[n..]
    );
    x.into_iter().zip(errors).collect()
}

fn bill(def: &UnitDef) -> String {
    let [steel, oil, chips] = def.cost.goods;
    format!(
        "{:>5} {:>4} {steel:>5} {oil:>4} {chips:>4} {:>6.1}",
        def.cost.money, def.cost.people, def.build
    )
}

/// The number after `name:` in the arguments.
fn number(args: &[&str], name: &str) -> Option<usize> {
    let mut found = args.iter().filter_map(|a| a.strip_prefix(name));
    found.next()?.strip_prefix(':')?.parse().ok()
}

pub fn run(args: &[&str]) {
    let words: Vec<String> = args
        .iter()
        .filter(|a| !a.contains(':') && !matches!(**a, "balance" | "prices"))
        .map(|a| a.to_lowercase())
        .collect();
    let wanted = |k: &UnitKind| {
        let name = k.def().name.to_lowercase();
        words.is_empty() || words.iter().any(|w| name.contains(w))
    };
    let mut kinds = kinds();

    if args.contains(&"prices") {
        println!("{:<44} {:>6}  {HEAD}", "", "price");
        for kind in kinds.into_iter().filter(wanted) {
            let def = kind.def();
            println!("{:<44} {:>6.0}  {}", def.name, price(kind), bill(def));
        }
        return;
    }
    kinds.retain(|k| k.fights());
    let mut dice = Dice(number(args, "dice").unwrap_or(1) as u64);
    let battles = number(args, "battles").unwrap_or(600);
    // A quarter on land alone, half with aircraft, where there are the most kinds, a quarter at sea.
    let far = number(args, "gap").map(|n| n as f32);
    let on = match far {
        Some(_) => [Field::Land; 4],
        None => [Field::Land, Field::Air, Field::Sea, Field::Air],
    };
    let cases: Vec<Case> = (0..battles)
        .map(|i| {
            let field = on[i % on.len()];
            let mut guests = kinds.clone();
            guests.retain(|k| fields(*k).contains(&field));
            let budget = usual(field).1;
            let armies = [0, 1].map(|_| {
                let budget = budget * (0.5 * (dice.roll() - 0.5)).exp();
                army(field, &guests, budget, &mut dice)
            });
            Case { field, armies }
        })
        .collect();
    let mut all = kinds.clone();
    for (kind, _) in cases.iter().flat_map(|c| c.armies.iter().flatten()) {
        if !all.contains(kind) {
            all.push(*kind);
        }
    }
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<f32>> = Mutex::new(vec![0.0; cases.len()]);
    let threads = std::thread::available_parallelism().map_or(8, |n| n.get());
    std::thread::scope(|scope| {
        for _ in 0..(threads - 3).max(1) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(case) = cases.get(i) else { break };
                    let [a, b] = &case.armies;
                    let gap = match case.field {
                        Field::Sea => 2.0 * GAP,
                        _ => far.unwrap_or(GAP),
                    };
                    let result = fight(case.field, [a, b], gap, i as u64 + 1);
                    results.lock().unwrap()[i] = result;
                }
            });
        }
    });
    let results = results.into_inner().unwrap();
    list(
        &all,
        |kind| vec![Part::Unit(kind)],
        &cases,
        &results,
        wanted,
    );
    if words.is_empty() {
        list(&all, Part::of, &cases, &results, wanted);
    }
}

/// Shows what all parts of these kinds are worth.
fn list(
    kinds: &[UnitKind],
    of: impl Fn(UnitKind) -> Vec<Part>,
    cases: &[Case],
    results: &[f32],
    wanted: impl Fn(&UnitKind) -> bool,
) {
    let mut sought: Vec<Part> = Vec::new();
    for part in kinds.iter().flat_map(|k| of(*k)) {
        if !sought.contains(&part) {
            sought.push(part);
        }
    }
    let found = explain(&sought, &of, cases, results);
    // What the machine takes them to be worth against the usual army, for those on land beside each other.
    let believes = |part: Part| match part {
        Part::Unit(kind) if kind.def().domain == Domain::Land => {
            let mut enemy = Mix::default();
            for (kind, count) in usual(Field::Land).0 {
                enemy.add(&Punch::of_unit(kind), count as f32);
            }
            Some(power::value(kind, &enemy, 1.0).sqrt()).filter(|v| *v > 0.0)
        }
        _ => None,
    };
    let both: Vec<(f64, f64)> = sought
        .iter()
        .zip(&found)
        .filter_map(|(p, (log, _))| {
            let real = f64::from(p.price()).ln() + log;
            Some((f64::from(believes(*p)?).ln(), real))
        })
        .collect();
    let count = both.len().max(1) as f64;
    let mean = |of: fn(&(f64, f64)) -> f64| both.iter().map(of).sum::<f64>() / count;
    let (x, y) = (mean(|b| b.0), mean(|b| b.1));
    let (xx, yy) = (mean(|b| b.0 * b.0) - x * x, mean(|b| b.1 * b.1) - y * y);
    let alike = (mean(|b| b.0 * b.1) - x * y) / (xx * yy).sqrt();
    if !both.is_empty() {
        println!("what the machine believes and what is so go together: {alike:.2}");
    }
    let seen = |part: Part| {
        let armies = cases.iter().flat_map(|c| &c.armies);
        armies
            .filter(|a| a.iter().any(|k| of(k.0).contains(&part)))
            .count()
    };
    println!(
        "{:<44} {:>6} {:>6} {:>6} {:>5} {:>7} {:>5}  {HEAD}",
        "", "price", "worth", "ratio", "+-", "machine", "seen"
    );
    for (part, (log, error)) in sought.iter().zip(&found) {
        let (name, bill) = match part {
            Part::Unit(kind) if !wanted(kind) => continue,
            Part::Unit(kind) => (kind.def().name.to_owned(), bill(kind.def())),
            part => (format!("{part:?}"), String::new()),
        };
        let price = part.price();
        let machine = believes(*part).map_or(String::new(), |v| {
            format!("{:.0}", (f64::from(v).ln() - x + y).exp())
        });
        println!(
            "{name:<44} {price:>6.0} {:>6.0} {:>6.2} {:>4.0}% {machine:>7} {:>5}  {bill}",
            f64::from(price) * log.exp(),
            log.exp(),
            error * 100.0,
            seen(*part),
        );
    }
}

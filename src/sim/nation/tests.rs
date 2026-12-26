use super::super::base::{self, Rules};
use super::super::fight::Gun;
use super::super::orders::Command;
use super::super::outcome::{Character, Level, Seat, Setup};
use super::super::rounds::Target;
use super::super::scenario;
use super::super::terrain::Terrain;
use super::super::travel::Mode;
use super::super::units::{Chassis, TICKS};
use super::super::*;
use super::perks::Stat;
use super::powers::USUAL;
use super::*;
use bevy::math::vec2;

const CHUNKS: IVec2 = IVec2::splat(6);
const HOME: Vec2 = vec2(384.0, 384.0);

fn plain() -> Sim {
    let land = Land::new(Arc::new(Terrain::plain(CHUNKS, 9.0)), Vec::new());
    let settings = Settings {
        threads: 4,
        nav_threads: 2,
        repeatable: true,
        unit_limit: 500,
    };
    let mut sim = Sim::new(land, CHUNKS, settings);
    for side in &mut sim.world.resource_mut::<Economy>().side {
        (side.money, side.people) = (1000.0, 100.0);
    }
    sim
}

fn run(sim: &mut Sim, seconds: f32) {
    (0..(seconds * TICKS) as u32).for_each(|_| sim.step());
}

fn order(sim: &mut Sim, job: Job) {
    sim.send(Command::Nation(job));
    sim.step();
}

fn nation(sim: &Sim, owner: usize) -> &Nation {
    &sim.world.resource::<Nations>().side[owner]
}

fn powers(sim: &Sim) -> &Powers {
    sim.world.resource::<Powers>()
}

fn stance(sim: &Sim, a: u8, b: u8) -> Stance {
    let relations = sim.world.resource::<Relations>();
    assert_eq!(relations.stance(a, b), relations.stance(b, a));
    relations.stance(a, b)
}

/// Finishes the research of something at once.
fn grant(sim: &mut Sim, owner: usize, perk: Perk) {
    advance(sim, owner as u8, &[perk]);
    assert!(nation(sim, owner).has(perk));
}

fn unit(sim: &mut Sim, kind: UnitKind, owner: u8, at: Vec2) -> Entity {
    sim.world.spawn(base::unit(kind, owner, at, 0.0)).id()
}

fn health(sim: &Sim, id: Entity) -> i32 {
    sim.world.get::<Health>(id).map_or(0, |h| h.0)
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn a_perk_brings_what_it_needs_and_is_paid_when_its_turn_comes() {
    let mut sim = plain();
    let perk = Perk::CONSCRIPTION;
    order(&mut sim, Job::Research { owner: 0, perk });
    let n = nation(&sim, 0);
    // The first is paid at once from what everybody starts with.
    assert_eq!(n.active, Some(Perk::FIVE_YEAR_PLAN));
    assert_eq!(n.queue, [Perk::COLLECTIVISM, perk]);
    assert_eq!(n.science, 0.0);
    assert!(!powers(&sim).any);
    // Without science it goes no farther than that.
    run(&mut sim, 12.0);
    let n = nation(&sim, 0);
    assert!(n.has(Perk::FIVE_YEAR_PLAN) && n.active.is_none());
    assert!(powers(&sim).any && near(powers(&sim).of(0, Stat::People), 1.25 + 0.3 * 0.225));
    assert!(near(powers(&sim).of(1, Stat::People), 1.0));
    // What is taken out of the plan takes along what needs it.
    let gone = Perk::COLLECTIVISM;
    order(
        &mut sim,
        Job::Forget {
            owner: 0,
            perk: gone,
        },
    );
    assert!(nation(&sim, 0).queue.is_empty());
    let news = &sim.world.resource::<Nations>().news;
    assert_eq!(news[0].2, News::Researched(Perk::FIVE_YEAR_PLAN));
}

#[test]
fn one_of_two_closes_the_other_and_what_is_given_up_is_paid_back() {
    let mut sim = plain();
    sim.world.resource_mut::<Nations>().side[0].science = 500.0;
    let (one, other) = (Perk::QUANTITY, Perk::QUALITY);
    order(
        &mut sim,
        Job::Research {
            owner: 0,
            perk: one,
        },
    );
    order(
        &mut sim,
        Job::Research {
            owner: 0,
            perk: other,
        },
    );
    let n = nation(&sim, 0);
    assert_eq!((n.active, n.queue.len()), (Some(one), 0));
    assert_eq!(n.science, 500.0 - 280.0);
    assert_eq!(n.ruled_out(other), Some(one));
    order(
        &mut sim,
        Job::Forget {
            owner: 0,
            perk: one,
        },
    );
    assert_eq!(nation(&sim, 0).science, 500.0);
    order(
        &mut sim,
        Job::Research {
            owner: 0,
            perk: other,
        },
    );
    assert_eq!(nation(&sim, 0).active, Some(other));
}

#[test]
fn workers_bring_chips_to_the_lab_and_it_makes_science() {
    let mut sim = plain();
    let lab = HOME + vec2(60.0, 0.0);
    use BuildingKind::*;
    scenario::build(
        &mut sim.world,
        &[(Headquarters, 0, HOME), (ResearchLab, 0, lab)],
    );
    for mut b in sim.world.query::<&mut Building>().iter_mut(&mut sim.world) {
        b.stock = if b.kind == Headquarters {
            [100, 50, 34]
        } else {
            [0; 3]
        };
    }
    for i in 0..4 {
        let at = HOME + vec2(-6.0 + 3.0 * i as f32, 30.0);
        unit(&mut sim, UnitKind::WORKER, 0, at);
    }
    let start = nation(&sim, 0).science;
    run(&mut sim, 90.0);
    let mut all = sim.world.query::<&Building>();
    let stock: Vec<i32> = all.iter(&sim.world).map(|b| b.stock[2]).collect();
    // Thirty stay for everybody else; four became science.
    assert_eq!(stock, [30, 0], "{:?}", nation(&sim, 0));
    let n = nation(&sim, 0);
    assert_eq!((n.science - start, n.labs, n.income), (24.0, 1, 0.0));
}

#[test]
fn perks_and_regime_add_up() {
    let mut sim = plain();
    grant(&mut sim, 0, Perk::MARTIAL_LAW);
    grant(&mut sim, 0, Perk::MOTORIZATION);
    grant(&mut sim, 0, Perk::ARMORED_CORPS);
    let (regime, share) = nation(&sim, 0).regime();
    assert_eq!(regime, Regime::Dictatorship);
    assert!(near(share, 0.44 / 0.80), "{share}");
    let p = powers(&sim);
    let skill = |kind| *p.skill(Unit { kind, owner: 0 });
    let tank = skill(UnitKind::TANK);
    assert!(near(tank.speed, 1.15 + 0.05 * share), "{tank:?}");
    assert!(near(tank.damage, 1.10 + 0.10 * share), "{tank:?}");
    assert!(near(tank.health, 1.15 + 0.10 * share), "{tank:?}");
    let man = skill(UnitKind::RIFLEMAN);
    assert!(near(man.speed, 1.0 + 0.05 * share) && man.damage == 1.0);
    assert!(near(p.of(0, Stat::Cost), 1.0 - 0.10 * share));
    let foreign = Unit {
        kind: UnitKind::TANK,
        owner: 1,
    };
    assert_eq!(*p.skill(foreign), USUAL);
}

#[test]
fn units_keep_their_share_of_the_health() {
    let mut sim = plain();
    let ids = [UnitKind::TANK, UnitKind::RIFLEMAN].map(|k| unit(&mut sim, k, 0, HOME));
    let before = ids.map(|id| health(&sim, id));
    sim.world.get_mut::<Health>(ids[0]).unwrap().0 = before[0] / 2;
    grant(&mut sim, 0, Perk::QUALITY);
    for (id, share) in [(ids[0], 0.5), (ids[1], 1.0)] {
        let full = powers(&sim).health(*sim.world.get::<Unit>(id).unwrap());
        let now = health(&sim, id) as f32 / full as f32;
        assert!((now - share).abs() < 0.001, "{now}");
    }
    assert!(health(&sim, ids[1]) >= (before[1] as f32 * 1.19) as i32);
}

/// How far a car gets in ten seconds.
fn drive(perks: &[Perk]) -> f32 {
    let mut sim = plain();
    perks.iter().for_each(|p| grant(&mut sim, 0, *p));
    let car = unit(&mut sim, UnitKind::CAR, 0, vec2(100.0, 384.0));
    sim.send(Command::Go {
        units: vec![car],
        goal: vec2(700.0, 384.0),
        mode: Mode::Move,
    });
    run(&mut sim, 10.0);
    sim.world.get::<Pos>(car).unwrap().0.x - 100.0
}

#[test]
fn whoever_is_faster_gets_farther() {
    let (usual, fast) = (drive(&[]), drive(&[Perk::MARTIAL_LAW, Perk::MOTORIZATION]));
    let share = fast / usual;
    // 15 % from the perk and a little from the regime.
    assert!((1.14..1.19).contains(&share), "{share}");
}

#[test]
fn factories_work_faster_and_cheaper() {
    let mut sim = plain();
    scenario::build(&mut sim.world, &[(BuildingKind::Barracks, 0, HOME)]);
    for mut b in sim.world.query::<&mut Building>().iter_mut(&mut sim.world) {
        b.stock = [50; 3];
    }
    grant(&mut sim, 0, Perk::FIVE_YEAR_PLAN);
    grant(&mut sim, 0, Perk::COLLECTIVISM);
    let kind = UnitKind::RIFLEMAN;
    let money = |sim: &Sim| sim.world.resource::<Economy>().side[0].money;
    let before = money(&sim);
    sim.send(Command::Make {
        owner: 0,
        kind,
        count: 1,
    });
    sim.step();
    let price = (kind.def().cost.money as f32 * 0.8).round();
    assert!((before - money(&sim) - f64::from(price)).abs() < 0.01);
    let time = powers(&sim).of(0, Stat::Time);
    assert!(time < 0.95, "{time}");
    run(&mut sim, kind.def().build * time + 0.2);
    assert_eq!(sim.world.query::<&Unit>().iter(&sim.world).count(), 1);
}

#[test]
fn who_hides_is_noticed_less_often() {
    let mut sim = plain();
    let hidden = unit(&mut sim, UnitKind::WORKER, 0, HOME);
    let plain_one = unit(&mut sim, UnitKind::WORKER, 1, HOME + vec2(40.0, 0.0));
    grant(&mut sim, 0, Perk::UNDERGROUND);
    grant(&mut sim, 0, Perk::GUERRILLA_CELLS);
    let (mut seen, mut other) = (0, 0);
    const TIMES: usize = 60;
    for _ in 0..TIMES {
        run(&mut sim, 2.0);
        let eyes = |id| sim.world.get::<Seen>(id).unwrap().eyes;
        assert_ne!(eyes(hidden) & 1, 0, "his own see him");
        seen += usize::from(eyes(hidden) & 2 != 0);
        other += usize::from(eyes(plain_one) & 1 != 0);
    }
    assert_eq!(other, TIMES);
    // 15 % of the time nobody looks.
    assert!((40..58).contains(&seen), "{seen}");
}

#[test]
fn whoever_rests_heals_after_the_right_research() {
    let mut sim = plain();
    let man = unit(&mut sim, UnitKind::RIFLEMAN, 0, HOME);
    let full = health(&sim, man);
    sim.world.get_mut::<Health>(man).unwrap().0 = full / 2;
    run(&mut sim, 15.0);
    assert_eq!(health(&sim, man), full / 2);
    grant(&mut sim, 0, Perk::FIELD_REPAIR);
    let half = health(&sim, man);
    run(&mut sim, 5.0);
    let after = health(&sim, man) - half;
    // Two percent of all a second.
    let tenth = powers(&sim).health(Unit {
        kind: UnitKind::RIFLEMAN,
        owner: 0,
    }) / 10;
    assert!((after - tenth).abs() <= tenth / 4, "{after} {tenth}");
}

#[test]
fn some_things_have_to_be_researched_first() {
    let mut sim = plain();
    let jet = UnitKind::all().find(|k| k.def().chassis == Chassis::HeavyFighter);
    let kind = jet.unwrap();
    let make = Command::Make {
        owner: 0,
        kind,
        count: 1,
    };
    let pad = Command::Build {
        kind: BuildingKind::LaunchPad,
        owner: 0,
        at: HOME,
        angle: 0.0,
    };
    let waiting = |sim: &Sim| sim.world.resource::<Economy>().side[0].queue.len();
    let built = |sim: &mut Sim| sim.world.query::<&Building>().iter(&sim.world).count();
    sim.send(make.clone());
    sim.send(pad.clone());
    sim.step();
    assert_eq!((waiting(&sim), built(&mut sim)), (0, 0));
    grant(&mut sim, 0, Perk::HEAVY_AIRFRAMES);
    grant(&mut sim, 0, Perk::ORBITAL_PROGRAM);
    let nations = sim.world.resource::<Nations>();
    assert!(nations.may_launch(0) && !nations.may_launch(1));
    sim.send(make);
    sim.send(pad);
    sim.step();
    assert_eq!((waiting(&sim), built(&mut sim)), (1, 1));
}

#[test]
fn friends_are_not_shot_at() {
    let mut sim = plain();
    let men: Vec<Entity> = (0..8)
        .map(|i| {
            let at = HOME + vec2(i as f32 * 3.0, 40.0 * (i % 2) as f32);
            unit(&mut sim, UnitKind::RIFLEMAN, i % 2, at)
        })
        .collect();
    let attack = Command::Attack {
        units: vec![men[0]],
        target: Target::Unit(men[1]),
    };
    let offer = |owner: u8, to: u8| Job::Offer {
        owner,
        to,
        pact: Pact::Alliance,
    };
    // Whoever offers the same as the other has already said yes.
    order(&mut sim, offer(0, 1));
    assert_eq!(stance(&sim, 0, 1), Stance::War);
    order(&mut sim, offer(1, 0));
    assert_eq!(stance(&sim, 0, 1), Stance::Allied);
    run(&mut sim, 2.0);
    let before: Vec<i32> = men.iter().map(|m| health(&sim, *m)).collect();
    sim.send(attack.clone());
    run(&mut sim, 3.0);
    let after: Vec<i32> = men.iter().map(|m| health(&sim, *m)).collect();
    assert_eq!(before, after);
    assert_eq!(sim.world.get::<Gun>(men[0]).unwrap().prey, None);
    // They also see with each other's eyes.
    let friends = sim.world.resource::<Relations>().friends;
    assert_eq!((friends[0], friends[1]), (0b11, 0b11));
    order(&mut sim, Job::War { owner: 1, on: 0 });
    assert_eq!(stance(&sim, 0, 1), Stance::War);
    run(&mut sim, 5.0);
    let left: i32 = men.iter().map(|m| health(&sim, *m)).sum();
    assert!(left < after.iter().sum());
}

#[test]
fn offers_are_answered_and_run_out() {
    let mut sim = plain();
    let peace = Job::Offer {
        owner: 0,
        to: 1,
        pact: Pact::Peace,
    };
    let answer = |yes| Job::Answer {
        owner: 1,
        by: 0,
        yes,
    };
    order(&mut sim, peace);
    order(&mut sim, answer(false));
    assert_eq!(stance(&sim, 0, 1), Stance::War);
    assert_eq!(sim.world.resource::<Nations>().offered(0, 1), None);
    order(&mut sim, peace);
    order(&mut sim, answer(true));
    assert_eq!(stance(&sim, 0, 1), Stance::Peace);
    let job = Job::Offer {
        owner: 1,
        to: 0,
        pact: Pact::Alliance,
    };
    order(&mut sim, job);
    let offered = |sim: &Sim| sim.world.resource::<Nations>().offered(1, 0);
    assert_eq!(offered(&sim), Some(Pact::Alliance));
    run(&mut sim, 61.0);
    assert_eq!(offered(&sim), None);
    order(&mut sim, Job::War { owner: 0, on: 1 });
    let last = sim.world.resource::<Nations>().news.last().unwrap();
    assert_eq!((last.1, last.2), (1, News::War { by: 0 }));
}

#[test]
fn the_machine_makes_friends_against_somebody_stronger() {
    let mut sim = plain();
    // The first is played by somebody, the third is a danger to all.
    for (owner, count) in [(0u8, 6), (1, 5), (2, 20)] {
        let at = vec2(100.0, 100.0) + Vec2::splat(230.0 * f32::from(owner));
        for i in 0..count {
            let at = at + vec2(i as f32 * 2.0, 0.0);
            unit(&mut sim, UnitKind::WORKER, owner, at);
        }
    }
    let rules = &mut *sim.world.resource_mut::<Rules>();
    rules.machine[1..3].fill(true);
    // The others only know what they have seen; this is about the way of the old one.
    rules.character[1..3].fill(Character::Old);
    sim.step();
    let offer = |to: u8, pact| Job::Offer { owner: 0, to, pact };
    order(&mut sim, offer(1, Pact::Alliance));
    order(&mut sim, offer(2, Pact::Peace));
    run(&mut sim, 4.0);
    assert_eq!(stance(&sim, 0, 1), Stance::Allied);
    assert_eq!(stance(&sim, 0, 2), Stance::War, "the strongest has no need");
}

#[test]
fn only_allies_get_gifts() {
    let mut sim = plain();
    let stores = [(0u8, HOME - vec2(120.0, 0.0)), (1, HOME + vec2(120.0, 0.0))];
    for (owner, at) in stores {
        scenario::build(&mut sim.world, &[(BuildingKind::Storage, owner, at)]);
    }
    for mut b in sim.world.query::<&mut Building>().iter_mut(&mut sim.world) {
        b.stock = if b.owner == 0 { [50, 0, 0] } else { [0; 3] };
    }
    let money = |sim: &Sim| {
        let side = &sim.world.resource::<Economy>().side;
        [side[0].money, side[1].money].map(f64::round)
    };
    let give = Job::Give {
        owner: 0,
        to: 1,
        money: 300,
        people: 10,
    };
    let load = Job::Load {
        owner: 0,
        to: 1,
        good: Good::Steel,
    };
    order(&mut sim, give);
    order(&mut sim, load);
    assert_eq!(money(&sim), [1000.0, 1000.0]);
    assert!(sim.world.resource::<Convoys>().0.is_empty());
    sim.world
        .resource_mut::<Relations>()
        .set(0, 1, Stance::Allied);
    order(&mut sim, give);
    assert_eq!(money(&sim), [700.0, 1300.0]);
    order(&mut sim, load);
    assert_eq!(sim.world.resource::<Convoys>().0.len(), 1);
    run(&mut sim, 60.0);
    let mut all = sim.world.query::<&Building>();
    let steel: Vec<i32> = all.iter(&sim.world).map(|b| b.stock[0]).collect();
    assert_eq!(steel, [30, 20]);
    // The truck has gone home and is gone.
    assert!(sim.world.resource::<Convoys>().0.is_empty());
    assert_eq!(sim.world.query::<&Unit>().iter(&sim.world).count(), 0);
}

#[test]
fn sixty_four_players_in_eight_teams() {
    let mut setup = Setup::default();
    setup.map = setup.map.with_slots(OWNERS);
    setup.seats[1..].fill(Seat::Machine(Level::Easy));
    setup.teams = std::array::from_fn(|o| 1 + o as u8 / 8);
    setup.fit();
    assert_eq!(
        setup.owners().count(),
        OWNERS,
        "the map has grown until it has room"
    );
    let settings = Settings {
        threads: 4,
        nav_threads: 2,
        repeatable: true,
        ..default()
    };
    let mut sim = Scenario::Match(setup).start(settings);
    run(&mut sim, 1.0);
    let mut all = sim.world.query::<&Building>();
    let homes: Vec<Vec2> = all
        .iter(&sim.world)
        .filter(|b| b.kind == BuildingKind::Headquarters)
        .map(|b| b.at)
        .collect();
    assert_eq!(homes.len(), OWNERS);
    for (i, a) in homes.iter().enumerate() {
        assert!(homes[i + 1..].iter().all(|b| a.distance(*b) > 400.0));
    }
    assert_eq!(sim.world.resource::<Outcome>().played, Owners::MAX);
    for owner in 0..OWNERS as u8 {
        let relations = sim.world.resource::<Relations>();
        let own = 0xff << (owner / 8 * 8);
        assert_eq!(relations.friends[owner as usize], own, "{owner}");
        assert_eq!(relations.enemies(owner), !own, "{owner}");
    }
    // Everybody but the last team gives up.
    (0..56).for_each(|owner| sim.send(Command::Surrender { owner }));
    run(&mut sim, 2.0);
    assert_eq!(sim.world.resource::<Outcome>().winners, 0xff << 56);
}

#[test]
fn eight_players_in_teams() {
    let mut setup = Setup::default();
    setup.seats[1..8].fill(Seat::Machine(Level::Easy));
    // Four pairs.
    setup.teams = std::array::from_fn(|o| 1 + o as u8 / 2);
    let settings = Settings {
        threads: 4,
        nav_threads: 2,
        repeatable: true,
        ..default()
    };
    let mut sim = Scenario::Match(setup).start(settings);
    run(&mut sim, 1.0);
    let mut all = sim.world.query::<&Building>();
    let homes: Vec<(u8, Vec2)> = all
        .iter(&sim.world)
        .filter(|b| b.kind == BuildingKind::Headquarters)
        .map(|b| (b.owner, b.at))
        .collect();
    assert_eq!(homes.len(), 8);
    for (i, a) in homes.iter().enumerate() {
        assert_eq!(homes.iter().filter(|b| b.0 == a.0).count(), 1);
        assert!(homes[i + 1..].iter().all(|b| a.1.distance(b.1) > 500.0));
    }
    for owner in 0..8 {
        let relations = sim.world.resource::<Relations>();
        assert_eq!(
            relations.enemies(owner) & 0xff,
            0xff & !(0b11 << (owner / 2 * 2))
        );
        assert_eq!(stance(&sim, owner, owner ^ 1), Stance::Allied);
    }
    assert_eq!(sim.world.resource::<Outcome>().played, 0xff);
    // The first six give up; peace between the last two pairs is not yet a victory.
    let give_up = |owner| Command::Surrender { owner };
    (4..8).for_each(|o| sim.send(give_up(o)));
    for (a, b) in [(0, 2), (0, 3), (1, 2), (1, 3)] {
        sim.world
            .resource_mut::<Relations>()
            .set(a, b, Stance::Peace);
    }
    run(&mut sim, 2.0);
    let outcome = *sim.world.resource::<Outcome>();
    assert_eq!((outcome.out, outcome.winners), (0xf0, 0));
    (2..4).for_each(|o| sim.send(give_up(o)));
    run(&mut sim, 2.0);
    assert_eq!(sim.world.resource::<Outcome>().winners, 0b11);
}

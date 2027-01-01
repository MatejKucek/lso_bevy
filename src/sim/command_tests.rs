//! Groups, fronts, operations, layouts, own designs, ferries.

use super::base;
use super::buildings::BuildingKind;
use super::designs::{self, Design, Designs, Module};
use super::economy::Economy;
use super::ferry::{self, Ferries};
use super::frame::Frame;
use super::fronts::{self, Fronts};
use super::groups::{self, Doing, Groups};
use super::layouts::{LAYOUTS, Layouts};
use super::operations::{self, Operations, Phase, Step};
use super::orders::Command;
use super::scenario;
use super::terrain::Terrain;
use super::travel::{Mode, Route};
use super::units::{Category, Chassis, Good, TICKS, UnitKind};
use super::weapons::Weapon;
use super::*;
use crate::same;
use bevy::math::vec2;

const CHUNKS: IVec2 = IVec2::splat(8);

fn flat() -> Sim {
    flat_with(true)
}

fn flat_with(repeatable: bool) -> Sim {
    let land = Land::new(Arc::new(Terrain::flat(CHUNKS)), Vec::new());
    let settings = Settings {
        threads: 4,
        nav_threads: 2,
        repeatable,
        unit_limit: 500,
    };
    Sim::new(land, CHUNKS, settings)
}

fn squad(sim: &mut Sim, kind: UnitKind, owner: u8, count: usize, at: Vec2) -> Vec<Entity> {
    let place = |i: usize| at + vec2((i % 5) as f32, (i / 5) as f32) * 8.0;
    (0..count)
        .map(|i| sim.world.spawn(base::unit(kind, owner, place(i), 0.0)).id())
        .collect()
}

fn run(sim: &mut Sim, seconds: f32) {
    (0..(seconds * TICKS) as u32).for_each(|_| sim.step());
}

fn at(sim: &Sim, id: Entity) -> Vec2 {
    sim.world.get::<Pos>(id).unwrap().0
}

fn form(sim: &mut Sim, number: u8, units: &[Entity], add: bool) {
    sim.send(Command::Group(groups::Job::Form {
        owner: 0,
        number,
        units: units.to_vec(),
        add,
    }));
}

fn group(sim: &Sim, number: u8) -> &groups::Group {
    let all = sim.world.resource::<Groups>();
    all.find(0, number).expect("such a group")
}

/// Seconds after which each of them has arrived.
fn arrivals(sim: &mut Sim, who: &[Entity], most: f32) -> Vec<f32> {
    let mut times = vec![f32::MAX; who.len()];
    for tick in 0..(most * TICKS) as u32 {
        sim.step();
        for (time, id) in times.iter_mut().zip(who) {
            if *time == f32::MAX && sim.world.get::<Route>(*id).unwrap().arrived {
                *time = tick as f32 / TICKS;
            }
        }
    }
    times
}

#[test]
fn a_group_arrives_together() {
    for together in [false, true] {
        let mut sim = flat();
        let mut who = squad(&mut sim, UnitKind::CAR, 0, 10, vec2(100.0, 100.0));
        who.extend(squad(&mut sim, UnitKind::TANK, 0, 10, vec2(60.0, 200.0)));
        form(&mut sim, 1, &who, false);
        if together {
            sim.send(Command::Group(groups::Job::Together {
                owner: 0,
                number: 1,
                on: true,
            }));
        }
        sim.send(Command::Go {
            units: who.clone(),
            goal: vec2(800.0, 500.0),
            mode: Mode::Move,
        });
        run(&mut sim, 5.0);
        assert_eq!(group(&sim, 1).doing, Doing::Going);
        let times = arrivals(&mut sim, &who, 60.0);
        let first = times.iter().copied().fold(f32::MAX, f32::min);
        let last = times.iter().copied().fold(0.0, f32::max);
        assert!(last < 60.0, "somebody never arrives");
        if together {
            assert!(last - first < 5.0, "from {first} to {last} s");
        } else {
            assert!(last - first > 12.0, "from {first} to {last} s");
        }
        run(&mut sim, 1.0);
        assert_eq!(group(&sim, 1).doing, Doing::Waiting);
        // An order for one of them alone is none for the group.
        sim.send(Command::Go {
            units: vec![who[0]],
            goal: vec2(400.0, 500.0),
            mode: Mode::Move,
        });
        let alone = arrivals(&mut sim, &who[..1], 20.0)[0];
        assert!(alone < 14.0, "a car takes {alone} s for 400 m");
    }
}

#[test]
fn a_group_counts_its_losses_and_nobody_is_in_two() {
    let mut sim = flat();
    let who = squad(&mut sim, UnitKind::CAR, 0, 10, vec2(100.0, 100.0));
    form(&mut sim, 1, &who, false);
    form(&mut sim, 2, &who[6..], false);
    run(&mut sim, 0.6);
    assert_eq!(group(&sim, 1).units.len(), 6);
    assert_eq!((group(&sim, 2).units.len(), group(&sim, 1).lost), (4, 0));
    sim.world.despawn(who[0]);
    sim.world.get_mut::<Health>(who[1]).unwrap().0 /= 2;
    run(&mut sim, 0.6);
    let first = group(&sim, 1);
    assert_eq!((first.units.len(), first.lost), (5, 1));
    assert!((first.health - 0.9).abs() < 0.01, "{}", first.health);
    form(&mut sim, 1, &who[6..7], true);
    run(&mut sim, 0.6);
    assert_eq!(group(&sim, 1).units.len(), 6);
    assert_eq!(group(&sim, 2).units.len(), 3);
    form(&mut sim, 2, &[], false);
    run(&mut sim, 0.6);
    assert_eq!(sim.world.resource::<Groups>().all.len(), 1);
}

#[test]
fn a_factory_fills_up_a_group_that_moves_on() {
    let mut sim = flat();
    let home = vec2(100.0, 100.0);
    scenario::build(&mut sim.world, &[(BuildingKind::VehicleFactory, 0, home)]);
    let factory = {
        let mut all = sim.world.query::<(Entity, &mut Building)>();
        let (id, mut b) = all.single_mut(&mut sim.world).unwrap();
        b.stock = [250; 3];
        id
    };
    let side = &mut sim.world.resource_mut::<Economy>().side[0];
    (side.money, side.people) = (1000.0, 100.0);
    let who = squad(&mut sim, UnitKind::TANK, 0, 5, vec2(400.0, 100.0));
    form(&mut sim, 3, &who, false);
    sim.send(Command::Group(groups::Job::Feed {
        owner: 0,
        building: factory,
        number: Some(3),
    }));
    sim.send(Command::Make {
        owner: 0,
        kind: UnitKind::CAR,
        count: 2,
    });
    sim.send(Command::Go {
        units: who,
        goal: vec2(500.0, 700.0),
        mode: Mode::Attack,
    });
    run(&mut sim, 15.0);
    assert!(!group(&sim, 3).coming.is_empty(), "nobody is on his way");
    run(&mut sim, 60.0);
    let now = group(&sim, 3).clone();
    assert_eq!((now.units.len(), now.coming.len()), (7, 0));
    for id in now.units.iter() {
        let far = at(&sim, *id).distance(vec2(500.0, 700.0));
        assert!(far < 60.0, "{far} m from where the group is");
    }
    // The rally point is an order that takes it back.
    sim.send(Command::Rally {
        owner: 0,
        building: Some(factory),
        at: vec2(300.0, 300.0),
    });
    run(&mut sim, 0.1);
    assert!(sim.world.resource::<Groups>().feeds.is_empty());
}

/// Metres between the two who are nearest to each other.
fn nearest(places: &[Vec2]) -> f32 {
    let pairs = (0..places.len()).flat_map(|i| (0..i).map(move |j| (i, j)));
    pairs
        .map(|(i, j)| places[i].distance(places[j]))
        .fold(f32::MAX, f32::min)
}

#[test]
fn posts_follow_the_bends_of_a_line() {
    let line = [vec2(0.0, 0.0), vec2(60.0, 0.0), vec2(90.0, 40.0)];
    let (places, wide) = fronts::posts(&line, 1.0, 60, 5.0);
    assert_eq!((places.len(), wide), (60, 23));
    let first = &places[..wide];
    assert!(first[0].distance(line[0]) < 0.01 && first[wide - 1].distance(line[2]) < 0.01);
    assert!(nearest(first) > 4.0, "{}", nearest(first));
    // The enemy is to the left, which is up here, so the others stand below.
    assert!(places[wide].y < -7.0 && places[2 * wide - 1].x > 90.0);
    let rough = [
        vec2(0.0, 0.0),
        vec2(20.0, 1.0),
        vec2(40.0, -1.0),
        line[1],
        line[2],
    ];
    assert_eq!(fronts::straighten(&rough, 3.0), line);
}

#[test]
fn a_front_is_manned_and_closes_its_gaps() {
    let mut sim = flat();
    let who = squad(&mut sim, UnitKind::IFV, 0, 24, vec2(200.0, 100.0));
    form(&mut sim, 1, &who, false);
    let line = vec![vec2(100.0, 400.0), vec2(200.0, 400.0), vec2(240.0, 450.0)];
    sim.send(Command::Front {
        owner: 0,
        units: who.clone(),
        line: line.clone(),
    });
    run(&mut sim, 40.0);
    let front = |sim: &Sim| sim.world.resource::<Fronts>().all[0].clone();
    let now = front(&sim);
    assert_eq!((now.group, now.posts.len()), (Some(1), 24));
    let places: Vec<Vec2> = who.iter().map(|id| at(&sim, *id)).collect();
    assert!(nearest(&places) > 6.0, "{}", nearest(&places));
    for (id, post) in now.posts.iter() {
        let far = at(&sim, *id).distance(*post);
        assert!(far < 3.0, "{far} m from its post");
    }
    // They look away from where they came from: the second rank is nearer to it.
    let wide = fronts::posts(&line, now.side, 24, 8.2).1;
    assert!(now.posts[0].1.y > now.posts[wide].1.y + 5.0);
    // Two of the first rank fall: only their places are taken by others from behind.
    let (first, last) = now.posts.split_at(wide);
    sim.world.despawn(first[3].0);
    sim.world.despawn(first[7].0);
    run(&mut sim, 15.0);
    let then = front(&sim);
    assert_eq!(then.posts.len(), 22);
    for (i, (before, after)) in first.iter().zip(then.posts.iter()).enumerate() {
        assert_eq!(before.0 == after.0, i != 3 && i != 7, "post {i}");
        assert!(at(&sim, after.0).distance(before.1) < 3.0);
    }
    assert!(last.iter().any(|p| p.0 == then.posts[3].0));
    // Another order takes them off it.
    sim.send(Command::Stop { units: who });
    run(&mut sim, 0.1);
    assert!(sim.world.resource::<Fronts>().all.is_empty());
}

fn standing(sim: &mut Sim) -> Vec<Building> {
    let mut all = sim.world.query::<&Building>();
    all.iter(&sim.world).copied().collect()
}

#[test]
fn the_buildings_of_a_layout_do_not_touch() {
    for layout in &LAYOUTS {
        for angle in [0.0, 0.7] {
            let places = layout.places(vec2(300.0, 300.0), angle);
            let frames: Vec<Frame> = places.map(|(k, at)| base::site(k, at, angle)).collect();
            for (i, frame) in frames.iter().enumerate() {
                let apart = |f: &Frame| !f.grown(2.0).overlaps(&frame.grown(2.0));
                assert!(frames[..i].iter().all(apart), "{} {i}", layout.name);
            }
        }
    }
}

#[test]
fn a_layout_is_built_as_money_comes() {
    let mut sim = flat();
    let purse = |sim: &mut Sim, money: f64| {
        let side = &mut sim.world.resource_mut::<Economy>().side[0];
        (side.money, side.people) = (money, 100.0);
    };
    // Enough for the bunker and one of the sentry guns.
    purse(&mut sim, 50.0);
    let (at, angle) = (vec2(300.0, 300.0), 0.5);
    let order = |layout| Command::Layout {
        owner: 0,
        layout,
        at,
        angle,
    };
    sim.send(order(0));
    run(&mut sim, 1.0);
    let built = standing(&mut sim);
    assert_eq!(built.len(), 2);
    let ahead = same::from_angle(angle);
    let second = at + ahead * 10.0 + ahead.perp() * 36.0;
    assert!(built.iter().all(|b| b.angle == angle && !b.done));
    assert!(built.iter().any(|b| b.at.distance(second) < 1.0));
    purse(&mut sim, 500.0);
    run(&mut sim, 1.0);
    assert_eq!(standing(&mut sim).len(), 4);
    assert!(sim.world.resource::<Layouts>().open.is_empty());
    // The same place again: what does not fit is moved a little or given up in the end, and can be taken back.
    sim.send(order(0));
    run(&mut sim, 1.0);
    sim.send(Command::Unlayout {
        owner: 0,
        layout: 0,
    });
    run(&mut sim, 0.1);
    assert!(sim.world.resource::<Layouts>().open.is_empty());
}

fn design(chassis: Chassis, weapons: &[Weapon], modules: &[Module]) -> Design {
    let mut design = Design::bare(chassis);
    weapons.iter().for_each(|w| design.arm(*w));
    modules.iter().for_each(|m| design.switch(*m));
    design
}

#[test]
fn a_design_is_the_sum_of_its_parts() {
    let two = design(
        Chassis::Tank,
        &[Weapon::TankGun, Weapon::MachineGun],
        &[Module::Radar],
    );
    assert_eq!(two.fault(), None);
    let kind = UnitKind::own(&two).unwrap();
    assert_eq!(UnitKind::own(&two), Some(kind));
    assert_eq!(kind.design(), Some(&two));
    let (def, plain) = (kind.def(), UnitKind::TANK.def());
    let (gun, (money, goods)) = (Weapon::MachineGun.def(), Module::Radar.price());
    assert_eq!(def.cost.money, plain.cost.money + gun.money + money);
    let steel = plain.cost.goods[0] + gun.goods[0] + goods[0];
    assert_eq!(def.cost.goods[0], steel);
    assert_eq!((def.radar, def.health), (2500.0, plain.health));
    assert!((two.mass() - 18.5).abs() < 1e-3);
    assert!((def.speed - 20.0 * (1.0 - 0.08 * 18.5 / 85.0)).abs() < 1e-3);
    // Everything in the catalog could be a design of the same weight and price.
    let mut most = two;
    most.arm(Weapon::Howitzer);
    assert_eq!(most, two);
    let car = design(Chassis::Car, &[Weapon::Howitzer, Weapon::AntiTank], &[]);
    assert!(UnitKind::own(&car).unwrap().def().speed < 20.0);
    let cargo = design(Chassis::Ifv, &[Weapon::Torpedo], &[Module::Cargo]);
    assert!(cargo.fault().is_some() && UnitKind::own(&cargo).is_none());
    let armed = design(Chassis::Car, &[Weapon::MachineGun], &[Module::Cargo]);
    assert!(armed.fault().is_some());
    // Whatever can be put together is of some use and gets an entry of its own.
    for category in Category::ALL {
        for chassis in category.rows() {
            for weapon in designs::weapons(*chassis) {
                let kind = UnitKind::own(&design(*chassis, &[*weapon], &[])).unwrap();
                assert!(kind.def().has(*weapon) && kind.def().speed > 0.0);
            }
        }
    }
}

/// A base that has everything it takes to make units.
fn factory(sim: &mut Sim, kind: BuildingKind, at: Vec2, stock: Goods) -> Entity {
    let new = sim.world.resource_scope(|world, mut land: Mut<Land>| {
        let mut commands = world.commands();
        let id = base::put_up(&mut commands, &mut land, kind, 0, at, true);
        world.flush();
        id
    });
    sim.world.get_mut::<Building>(new).unwrap().stock = stock;
    new
}

#[test]
fn a_design_is_made_like_any_other_unit() {
    let mut sim = flat();
    let works = factory(
        &mut sim,
        BuildingKind::VehicleFactory,
        vec2(300.0, 300.0),
        [60, 40, 30],
    );
    let side = &mut sim.world.resource_mut::<Economy>().side[0];
    (side.money, side.people) = (1000.0, 100.0);
    let mine = design(
        Chassis::Ifv,
        &[Weapon::AntiAir, Weapon::AntiTank],
        &[Module::Jammer],
    );
    sim.send(Command::Design(designs::Job::Keep {
        owner: 0,
        design: mine,
        name: "Watchman".into(),
        instead: None,
    }));
    run(&mut sim, 0.1);
    let designs = sim.world.resource::<Designs>();
    let kind = designs.own[0][0];
    assert_eq!(designs.name(0, kind), "Watchman");
    // The same parts under another name are the same unit, and another one can take its place.
    let mut list = designs.clone();
    let keep = |design, name: &str, instead| designs::Job::Keep {
        owner: 0,
        design,
        name: name.into(),
        instead,
    };
    list.carry_out(keep(mine, "Guard", None));
    assert_eq!((list.own[0].len(), list.name(0, kind)), (1, "Guard"));
    let other = design(Chassis::Ifv, &[Weapon::AntiAir], &[]);
    list.carry_out(keep(other, "Other", Some(kind)));
    assert_eq!(list.own[0], [UnitKind::own(&other).unwrap()]);
    assert_eq!(list.name(0, list.own[0][0]), "Other");
    sim.send(Command::Make {
        owner: 0,
        kind,
        count: 1,
    });
    run(&mut sim, kind.def().build + 2.0);
    let mut units = sim.world.query::<&Unit>();
    assert_eq!(units.iter(&sim.world).filter(|u| u.kind == kind).count(), 1);
    let cost = kind.def().cost;
    let left = sim.world.get::<Building>(works).unwrap().stock;
    assert_eq!(left[0], 60 - cost.goods[0]);
    let money = sim.world.resource::<Economy>().side[0].money;
    assert!(
        (money - f64::from(1000 - cost.money)).abs() < 1.0,
        "{money}"
    );
}

#[test]
fn a_factory_makes_only_what_it_shall() {
    let mut sim = flat();
    let [one, two] = [300.0, 400.0].map(|x| {
        let at = vec2(x, 300.0);
        factory(&mut sim, BuildingKind::VehicleFactory, at, [60, 40, 10])
    });
    let side = &mut sim.world.resource_mut::<Economy>().side[0];
    (side.money, side.people) = (1000.0, 100.0);
    sim.send(Command::Only {
        owner: 0,
        building: one,
        kind: Some(UnitKind::TRUCK),
    });
    run(&mut sim, 0.1);
    let b = |sim: &Sim, id: Entity| *sim.world.get::<Building>(id).unwrap();
    // Trucks take no chips, so none are brought.
    assert_eq!(b(&sim, one).wants(Good::Chips), 0);
    assert!(b(&sim, one).wants(Good::Steel) > 0 && b(&sim, two).wants(Good::Chips) > 0);
    for kind in [
        UnitKind::CAR,
        UnitKind::CAR,
        UnitKind::TRUCK,
        UnitKind::TRUCK,
    ] {
        sim.send(Command::Make {
            owner: 0,
            kind,
            count: 1,
        });
    }
    run(&mut sim, 0.2);
    assert_eq!(b(&sim, one).making, Some(UnitKind::TRUCK));
    assert_eq!(b(&sim, two).making, Some(UnitKind::CAR));
    sim.send(Command::Only {
        owner: 0,
        building: one,
        kind: None,
    });
    run(&mut sim, 0.1);
    assert!(b(&sim, one).wants(Good::Chips) > 0);
}

fn draw(sim: &mut Sim, operation: Option<u8>, units: &[Entity], places: &[Vec2]) {
    sim.send(Command::Operation(operations::Job::Draw {
        owner: 0,
        operation,
        units: units.to_vec(),
        places: places.to_vec(),
    }));
    run(sim, 0.1);
}

#[test]
fn an_operation_starts_together_and_arrives_together() {
    let mut sim = flat();
    let near = squad(&mut sim, UnitKind::TANK, 0, 6, vec2(300.0, 300.0));
    let far = squad(&mut sim, UnitKind::TANK, 0, 6, vec2(100.0, 100.0));
    form(&mut sim, 4, &near, false);
    draw(
        &mut sim,
        None,
        &near,
        &[vec2(300.0, 350.0), vec2(500.0, 450.0)],
    );
    let long = [vec2(100.0, 150.0), vec2(100.0, 700.0), vec2(500.0, 700.0)];
    draw(&mut sim, Some(1), &far, &long);
    let plan = |sim: &Sim| sim.world.resource::<Operations>().all[0].clone();
    let now = plan(&sim);
    // The second one was no group yet, and gets the first free number.
    let numbers: Vec<u8> = now.arrows.iter().map(|a| a.group).collect();
    assert_eq!((numbers, now.phase), (vec![4, 1], Phase::Gathering));
    run(&mut sim, 15.0);
    assert_eq!(plan(&sim).phase, Phase::Ready);
    let waits = at(&sim, near[0]);
    sim.send(Command::Operation(operations::Job::Start {
        owner: 0,
        number: 1,
    }));
    run(&mut sim, 5.0);
    assert!(at(&sim, near[0]).distance(waits) < 1.0, "it leaves later");
    let mut there = [0.0f32; 2];
    for second in 0..120 {
        run(&mut sim, 1.0);
        for (time, arrow) in there.iter_mut().zip(plan(&sim).arrows) {
            if *time == 0.0 && arrow.step == Step::There {
                *time = second as f32;
            }
        }
    }
    assert!(there.iter().all(|t| *t > 20.0), "{there:?}");
    assert!((there[0] - there[1]).abs() < 10.0, "{there:?}");
    assert_eq!(plan(&sim).phase, Phase::Holding);
    // Back to where they came from; whoever gets another order is no longer part of it.
    sim.send(Command::Operation(operations::Job::Recall {
        owner: 0,
        number: 1,
    }));
    run(&mut sim, 60.0);
    assert!(at(&sim, near[0]).distance(vec2(300.0, 350.0)) < 40.0);
    sim.send(Command::Stop { units: near });
    run(&mut sim, 0.1);
    assert_eq!(plan(&sim).arrows.len(), 1);
}

fn ferry(units: &[Entity], goal: Vec2) -> Command {
    Command::Ferry(ferry::Job::Go {
        owner: 0,
        units: units.to_vec(),
        goal,
    })
}

#[test]
fn a_truck_takes_men_far_away_and_comes_back() {
    let mut sim = flat();
    let truck = squad(&mut sim, UnitKind::TRUCK, 0, 1, vec2(150.0, 100.0))[0];
    let men = squad(&mut sim, UnitKind::RIFLEMAN, 0, 20, vec2(100.0, 100.0));
    let goal = vec2(700.0, 600.0);
    sim.send(ferry(&men, goal));
    let (mut home, mut there) = (0.0, 0.0);
    for second in 0..240 {
        run(&mut sim, 1.0);
        let done = men.iter().filter(|m| {
            let at = sim.world.get::<Pos>(**m);
            at.is_some_and(|p| p.0.distance(goal) < 40.0)
        });
        if done.count() == men.len() && there == 0.0 {
            there = second as f32;
        }
        home = at(&sim, truck).distance(vec2(150.0, 100.0));
    }
    // On foot it takes 310 s. The truck has 12 seats and goes twice.
    assert!(there > 0.0 && there < 200.0, "{there} s");
    let ferries = sim.world.resource::<Ferries>();
    assert!(ferries.rides.is_empty() && ferries.trips.is_empty());
    assert!(home < 300.0, "{home}");
}

/// They need longer to the truck than it waits for them.
#[test]
fn whoever_is_slow_to_get_to_the_truck_is_taken_all_the_same() {
    let mut sim = flat();
    squad(&mut sim, UnitKind::TRUCK, 0, 1, vec2(400.0, 100.0));
    let men = squad(&mut sim, UnitKind::RIFLEMAN, 0, 8, vec2(100.0, 100.0));
    let goal = vec2(500.0, 900.0);
    sim.send(ferry(&men, goal));
    // On foot it takes 350 s.
    run(&mut sim, 270.0);
    let ferries = sim.world.resource::<Ferries>();
    assert!(ferries.rides.is_empty(), "{:?}", ferries.rides.len());
    for id in men {
        let there = sim.world.get::<Pos>(id).map(|p| p.0.distance(goal));
        assert!(there.is_some_and(|far| far < 40.0), "{there:?}");
    }
}

#[test]
fn whoever_finds_no_carrier_walks_or_waits() {
    let mut sim = flat();
    let men = squad(&mut sim, UnitKind::RIFLEMAN, 0, 4, vec2(100.0, 100.0));
    sim.send(ferry(&men, vec2(160.0, 100.0)));
    run(&mut sim, 40.0);
    assert!(at(&sim, men[0]).distance(vec2(160.0, 100.0)) < 15.0);
    assert!(sim.world.resource::<Ferries>().rides.is_empty());
}

#[test]
fn a_crew_takes_what_a_factory_makes_to_its_rally_point() {
    let mut sim = flat();
    let rally = vec2(800.0, 800.0);
    let works = factory(
        &mut sim,
        BuildingKind::Barracks,
        vec2(150.0, 150.0),
        [60; 3],
    );
    let truck = squad(&mut sim, UnitKind::TRUCK, 0, 1, vec2(300.0, 100.0))[0];
    let side = &mut sim.world.resource_mut::<Economy>().side[0];
    (side.money, side.people) = (5000.0, 100.0);
    sim.send(Command::Rally {
        owner: 0,
        building: Some(works),
        at: rally,
    });
    sim.send(Command::Ferry(ferry::Job::Crew {
        owner: 0,
        units: vec![truck],
        factory: works,
    }));
    run(&mut sim, 15.0);
    assert!(at(&sim, truck).distance(vec2(150.0, 150.0)) < 100.0);
    sim.send(Command::Make {
        owner: 0,
        kind: UnitKind::RIFLEMAN,
        count: 12,
    });
    run(&mut sim, 150.0);
    let mut men = sim.world.query::<(&Pos, &Unit)>();
    let there = men
        .iter(&sim.world)
        .filter(|(at, unit)| unit.kind == UnitKind::RIFLEMAN && at.0.distance(rally) < 60.0);
    assert_eq!(there.count(), 12);
    run(&mut sim, 40.0);
    assert!(at(&sim, truck).distance(vec2(150.0, 150.0)) < 150.0);
}

#[test]
fn all_of_it_works_in_a_real_game_too() {
    // There nobody waits for the threads that look for a way.
    let mut sim = flat_with(false);
    let real = |sim: &mut Sim, seconds: f32| {
        for _ in 0..(seconds * TICKS) as u32 {
            sim.step();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    };
    let tanks = squad(&mut sim, UnitKind::TANK, 0, 6, vec2(300.0, 300.0));
    let others = squad(&mut sim, UnitKind::TANK, 0, 6, vec2(100.0, 100.0));
    let holders = squad(&mut sim, UnitKind::TANK, 0, 9, vec2(700.0, 100.0));
    squad(&mut sim, UnitKind::TRUCK, 0, 1, vec2(150.0, 700.0));
    let men = squad(&mut sim, UnitKind::RIFLEMAN, 0, 10, vec2(100.0, 700.0));
    let (left, right) = (vec2(600.0, 400.0), vec2(600.0, 600.0));
    draw(&mut sim, None, &tanks, &[vec2(300.0, 350.0), left]);
    draw(&mut sim, Some(1), &others, &[vec2(150.0, 150.0), right]);
    let line = [vec2(800.0, 200.0), vec2(900.0, 300.0)];
    sim.send(Command::Front {
        owner: 0,
        units: holders.clone(),
        line: line.to_vec(),
    });
    let goal = vec2(700.0, 900.0);
    sim.send(ferry(&men, goal));
    real(&mut sim, 20.0);
    sim.send(Command::Operation(operations::Job::Start {
        owner: 0,
        number: 1,
    }));
    real(&mut sim, 110.0);
    let near = |who: &[Entity], place: Vec2, most: f32| {
        let far = who.iter().map(|id| at(&sim, *id).distance(place));
        let far = far.fold(0.0, f32::max);
        assert!(far < most, "{far} m from {place}");
    };
    near(&tanks, left, 60.0);
    near(&others, right, 60.0);
    near(&holders, line[0].midpoint(line[1]), 85.0);
    near(&men, goal, 60.0);
}

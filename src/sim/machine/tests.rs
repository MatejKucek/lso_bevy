//! Tests of the machine.

use super::super::base::{self, Rules};
use super::super::buildings::BuildingKind;
use super::super::fight::Gun;
use super::super::maps;
use super::super::nation::perks::Perk;
use super::super::nation::relations::{Pact, Stance};
use super::super::orders::Command;
use super::super::outcome::{Character, Level, Seat, Setup};
use super::super::rounds::Target;
use super::super::scenario::build;
use super::super::terrain::Terrain;
use super::super::travel::{Mode, Order};
use super::super::units::Class;
use super::super::units::{Chassis, TICKS, UnitKind};
use super::super::*;
use super::super::{ferry, nation, scenario};
use super::drops::lifter;
use super::forts::sapper;
use super::navy::{carrier, hears, is_sub};
use super::power::{Mix, Punch};
use super::production::eyes;
use super::senses::{Foe, Mark};
use super::war::{Plan, Squad};
use super::{Machine, Mind, Orders, View};
use bevy::ecs::system::RunSystemOnce;
use bevy::math::vec2;
use std::sync::atomic::Ordering::Relaxed;

/// Two machines on two square kilometres.
fn two(characters: [Character; 2]) -> Sim {
    let mut setup = Setup::default();
    setup.map.map = maps::find("plains").unwrap();
    setup.map.size = 2;
    for (seat, character) in characters.into_iter().enumerate() {
        setup.seats[seat] = Seat::Machine(Level::Medium);
        setup.characters[seat] = character;
    }
    setup.fit();
    Scenario::Match(setup).start(Settings {
        threads: 2,
        nav_threads: 1,
        repeatable: true,
        ..Settings::default()
    })
}

fn run(sim: &mut Sim, seconds: f32) {
    (0..(seconds * TICKS) as u32).for_each(|_| sim.step());
}

#[test]
fn it_builds_and_knows_only_what_it_has_seen() {
    let mut sim = two([Character::General, Character::Old]);
    run(&mut sim, 5.0);
    let machine = sim.world.resource::<Machine>();
    assert!(machine.minds[1].is_none(), "the old one does not think");
    let mind = machine.minds[0].as_ref().unwrap();
    assert!(mind.senses.houses.len() >= 10);
    assert!(mind.senses.marks.is_empty(), "nobody has been there");
    assert!(mind.senses.foes.is_empty());

    run(&mut sim, 235.0);
    let mut count = [0; 2];
    for b in sim.world.query::<&Building>().iter(&sim.world) {
        count[b.owner as usize] += usize::from(b.done);
    }
    let side = &sim.world.resource::<economy::Economy>().side;
    println!(
        "{count:?} buildings, money {:.0}, made {:?}",
        side[0].money, side[0].made
    );
    assert!(count[0] >= 20, "{count:?} buildings");
    assert!(side[0].made[0] > 100, "steel {:?}", side[0].made);
    assert!(side[0].income[0] > side[1].income[0] * 0.8);

    // What it knows of the other are things that he has or had, and that somebody has looked at.
    let mind = sim.world.resource::<Machine>().minds[0].as_ref().unwrap();
    let marks: Vec<Entity> = mind.senses.marks.iter().map(|m| m.id).collect();
    for id in marks {
        if let Ok(b) = sim.world.query::<&Building>().get(&sim.world, id) {
            assert!(b.owner == 1 && b.noticed & 1 != 0);
        }
    }
}

/// Two islands with the sea between them, the second one without anybody who thinks. An army and its ships wait on
/// the first one, and it has been on the other one before.
fn islands(home: Vec2, there: Vec2) -> Sim {
    islands_in(12, home, there)
}

fn islands_in(chunks: i32, home: Vec2, there: Vec2) -> Sim {
    let chunks = IVec2::splat(chunks);
    let terrain = Terrain::from_heights(chunks, |p| {
        let shore = 170.0 - p.distance(home).min(p.distance(there));
        (shore * 0.3).clamp(-20.0, 5.0)
    });
    let land = Land::new(Arc::new(terrain), Vec::new());
    let settings = Settings {
        threads: 2,
        nav_threads: 1,
        repeatable: true,
        ..Settings::default()
    };
    let mut sim = Sim::new(land, chunks, settings);
    let list = [
        (BuildingKind::Headquarters, 0, home),
        (BuildingKind::Shipyard, 0, home + vec2(152.0, 0.0)),
        (BuildingKind::Barracks, 1, there),
    ];
    sim.install(|world| build(world, &list));
    let ship = UnitKind::find(Chassis::CargoShip, "Cargo").unwrap();
    for i in 0..3 {
        let at = home + vec2(230.0, i as f32 * 60.0 - 60.0);
        sim.world.spawn(base::unit(ship, 0, at, 0.0));
    }
    sim.world.resource_mut::<Rules>().machine[0] = true;
    run(&mut sim, 2.0);
    // Earlier they would leave before anybody knows where to.
    for i in 0..12 {
        let at = home + vec2((i % 4) as f32 * 14.0 - 90.0, (i / 4) as f32 * 14.0 + 40.0);
        sim.world.spawn(base::unit(UnitKind::TANK, 0, at, 0.0));
    }
    // It has been there before.
    let mut all = sim.world.query::<(Entity, &Building)>();
    let (id, b) = all.iter(&sim.world).find(|(_, b)| b.owner == 1).unwrap();
    let mark = Mark {
        id,
        kind: b.kind,
        owner: 1,
        at: b.at,
        seen: 0,
    };
    mind(&mut sim).senses.marks.push(mark);
    sim
}

#[test]
fn an_army_goes_over_the_sea() {
    let (home, there) = (vec2(250.0, 768.0), vec2(1280.0, 768.0));
    let mut sim = islands(home, there);
    let mut most = 0;
    for _ in 0..30 {
        run(&mut sim, 10.0);
        let mut tanks = sim.world.query::<(&Unit, &Pos)>();
        let tanks = tanks.iter(&sim.world).filter(|(u, p)| {
            u.kind == UnitKind::TANK && u.owner == 0 && p.0.distance(there) < 180.0
        });
        most = most.max(tanks.count());
    }
    assert!(most >= 6, "{most} tanks got there");
    let mut left = sim.world.query::<&Building>();
    let left = left.iter(&sim.world).filter(|b| b.owner == 1).count();
    assert_eq!(left, 0, "they have fought there");
}

#[test]
fn the_next_ones_leave_while_the_first_are_at_sea() {
    let (home, there) = (vec2(250.0, 768.0), vec2(1280.0, 768.0));
    let mut sim = islands(home, there);
    run(&mut sim, 20.0);
    let first = mind(&mut sim).at_sea().count();
    assert!(first >= 8, "{first}");
    let ship = UnitKind::find(Chassis::CargoShip, "Cargo").unwrap();
    for i in 0..2 {
        put(
            &mut sim,
            ship,
            0,
            1,
            home + vec2(250.0, i as f32 * 80.0 - 200.0),
        );
    }
    put(&mut sim, UnitKind::TANK, 0, 8, home + vec2(-60.0, -80.0));
    run(&mut sim, 15.0);
    let both = mind(&mut sim).at_sea().count();
    assert!(both >= first + 8, "{first} and then {both}");
}

/// The factories would spend all of it on more of those who cannot get away.
#[test]
fn ships_come_first_when_an_army_waits_for_them() {
    let (home, there) = (vec2(250.0, 768.0), vec2(1280.0, 768.0));
    let mut sim = islands(home, there);
    put(
        &mut sim,
        UnitKind::RIFLEMAN,
        0,
        40,
        home + vec2(-60.0, -80.0),
    );
    run(&mut sim, 3.0);
    let ship = UnitKind::find(Chassis::CargoShip, "Cargo").unwrap();
    let price = f64::from(ship.def().cost.money);
    enrich(&mut sim, price + 20.0);
    let makes = |orders: &Orders, what: UnitKind| {
        let made = |o: &Command| matches!(o, Command::Make { kind, .. } if *kind == what);
        orders.iter().any(made)
    };
    for late in [false, true] {
        let orders = ask(&mut sim, move |mind, view, orders| {
            mind.look(view);
            mind.senses.tick += if late { 12_000 } else { 0 };
            mind.sea.across = true;
            mind.sea.odds = 2.0;
            mind.hire(view, orders);
            assert_eq!(mind.fare(view) > 0.0, late);
        });
        assert_eq!(makes(&orders, ship), late);
    }
}

/// A base by the water that can pay for anything, with these goods in its headquarters and in its yard.
fn harbour_with(stock: [i32; 3], yard: [i32; 3]) -> Sim {
    let mut sim = islands(vec2(250.0, 768.0), vec2(1280.0, 768.0));
    run(&mut sim, 1.0);
    let mut all = sim.world.query::<&mut Building>();
    for mut b in all.iter_mut(&mut sim.world).filter(|b| b.owner == 0) {
        match b.kind {
            BuildingKind::Headquarters => b.stock = stock,
            BuildingKind::Shipyard => b.stock = yard,
            _ => {}
        }
    }
    enrich(&mut sim, 1000.0);
    sim.world.resource_mut::<economy::Economy>().side[0].people = 200.0;
    sim
}

/// What it puts up, one after the other, without waiting for any of it.
fn raises(sim: &mut Sim) -> Option<BuildingKind> {
    let orders = ask(sim, |mind, view, orders| {
        mind.look(view);
        mind.raise(view, orders);
    });
    orders.iter().find_map(|o| match o {
        Command::Build { kind, .. } => Some(*kind),
        _ => None,
    })
}

/// The factories by the water unload in the yard. Once a machine that had lost its only factory for vehicles never built
/// another one, because it found no chips in its stores, with 387 of them in the yard.
#[test]
fn what_a_yard_has_too_much_of_is_built_with() {
    let mut sim = harbour_with([200, 200, 0], [60, 40, 200]);
    assert_eq!(raises(&mut sim), Some(BuildingKind::VehicleFactory));
    // This much it needs itself.
    let mut sim = harbour_with([200, 200, 0], [60, 40, 24]);
    assert_ne!(raises(&mut sim), Some(BuildingKind::VehicleFactory));
}

#[test]
fn nothing_else_takes_what_the_first_factory_waits_for() {
    let mut sim = harbour_with([200, 200, 2], [60, 40, 24]);
    let kind = raises(&mut sim);
    let chips = kind.map_or(0, |k| k.def().cost.goods[2]);
    assert_eq!(chips, 0, "{kind:?}");
}

/// Once two pits were all there ever were on an island, because one of the usual size found no room any more.
#[test]
fn where_a_large_pit_finds_no_room_a_small_one_is_dug() {
    let (chunks, home) = (IVec2::splat(12), vec2(768.0, 768.0));
    let terrain = Terrain::from_heights(chunks, |p| {
        ((240.0 - p.distance(home)) * 0.3).clamp(-20.0, 5.0)
    });
    let land = Land::new(Arc::new(terrain), Vec::new());
    let settings = Settings {
        threads: 2,
        nav_threads: 1,
        repeatable: true,
        ..Settings::default()
    };
    let mut sim = Sim::new(land, chunks, settings);
    sim.install(|world| build(world, &[(BuildingKind::Headquarters, 0, home)]));
    sim.world.resource_mut::<Rules>().machine[0] = true;
    run(&mut sim, 60.0);
    let pits = &sim.world.resource::<pit::Pits>().0;
    let sizes: Vec<f32> = pits.iter().map(|p| p.radius).collect();
    assert!(
        !sizes.is_empty() && sizes.iter().all(|r| *r == 60.0),
        "{sizes:?}"
    );
}

/// On an island nobody comes to sell steel. Once the last few houses of the enemy stood for want of an army, with 7000 of
/// money unspent.
#[test]
fn idle_money_becomes_workers_where_nobody_sells_steel() {
    let mut sim = harbour_with([200; 3], [60, 40, 24]);
    for (money, late, more) in [
        (5000.0, true, true),
        (300.0, true, false),
        (5000.0, false, false),
    ] {
        enrich(&mut sim, money);
        ask(&mut sim, move |mind, view, _| {
            mind.look(view);
            mind.senses.tick += if late { 12_000 } else { 0 };
            assert_eq!(mind.most_workers(view) > mind.traits.workers, more);
        });
    }
}

/// All they have seen of him is a rig at sea. No army can go there, so they look for him on land.
#[test]
fn an_army_goes_over_the_sea_for_more_than_a_rig() {
    let (home, there) = (vec2(250.0, 768.0), vec2(1280.0, 768.0));
    let mut sim = islands(home, there);
    let rig = (BuildingKind::OilRig, 1, vec2(1280.0, 420.0));
    sim.install(|world| build(world, &[rig]));
    let mut all = sim.world.query::<(Entity, &Building)>();
    let mut all = all.iter(&sim.world);
    let (id, at) = all
        .find(|(_, b)| b.kind == BuildingKind::OilRig)
        .map(|(id, b)| (id, b.at))
        .unwrap();
    mind(&mut sim).senses.marks = vec![Mark {
        id,
        kind: BuildingKind::OilRig,
        owner: 1,
        at,
        seen: 0,
    }];
    let mut most = 0;
    for _ in 0..30 {
        run(&mut sim, 10.0);
        let mut tanks = sim.world.query::<(&Unit, &Pos)>();
        let tanks = tanks.iter(&sim.world).filter(|(u, p)| {
            u.kind == UnitKind::TANK && u.owner == 0 && p.0.distance(there) < 180.0
        });
        most = most.max(tanks.count());
    }
    assert!(most >= 6, "{most} tanks got there");
}

fn mind(sim: &mut Sim) -> &mut Mind {
    let machine = sim.world.resource_mut::<Machine>().into_inner();
    machine.minds[0].as_mut().expect("it plays")
}

/// Flat land with these buildings. A machine plays the first side, without money, and nobody the others.
fn camp(chunks: i32, list: &[(BuildingKind, u8, Vec2)]) -> Sim {
    let chunks = IVec2::splat(chunks);
    let land = Land::new(Arc::new(Terrain::flat(chunks)), Vec::new());
    let settings = Settings {
        threads: 2,
        nav_threads: 1,
        repeatable: true,
        unit_limit: 300,
    };
    let mut sim = Sim::new(land, chunks, settings);
    sim.install(|world| build(world, list));
    sim.world.resource_mut::<Rules>().machine[0] = true;
    enrich(&mut sim, 0.0);
    sim
}

fn enrich(sim: &mut Sim, money: f64) {
    let side = &mut sim.world.resource_mut::<economy::Economy>().side[0];
    (side.money, side.people) = (money, 0.0);
}

fn put(sim: &mut Sim, kind: UnitKind, owner: u8, count: usize, at: Vec2) -> Vec<Entity> {
    let place = |i: usize| at + vec2((i % 6) as f32, (i / 6) as f32) * 10.0;
    let units = (0..count).map(|i| base::unit(kind, owner, place(i), 0.0));
    let units: Vec<_> = units.collect();
    units.into_iter().map(|u| sim.world.spawn(u).id()).collect()
}

/// It has seen all buildings there are.
fn show(sim: &mut Sim) {
    let mut all = sim.world.query::<&mut Building>();
    all.iter_mut(&mut sim.world)
        .for_each(|mut b| b.noticed |= 1);
}

fn at(sim: &Sim, id: Entity) -> Option<Vec2> {
    sim.world.get::<Pos>(id).map(|p| p.0)
}

fn alive(sim: &Sim, units: &[Entity]) -> usize {
    units.iter().filter(|id| at(sim, **id).is_some()).count()
}

/// Two bases far from each other with convoys, and fast vehicles of the machine at its own.
fn with_convoys(units: usize) -> (Sim, Vec<Entity>, [Vec2; 2]) {
    let (home, there) = (vec2(500.0, 1500.0), vec2(2600.0, 1100.0));
    let mill = there + vec2(0.0, 1000.0);
    let list = [
        (BuildingKind::Headquarters, 0, home),
        (BuildingKind::VehicleFactory, 1, there),
        (BuildingKind::SteelMill, 1, mill),
        // Where he lives nobody lies in wait.
        (BuildingKind::Headquarters, 1, vec2(2600.0, 250.0)),
    ];
    let mut sim = camp(24, &list);
    sim.world.resource_mut::<convoy::Convoys>().on[..2].fill(true);
    let units = put(&mut sim, UnitKind::CAR, 0, units, home + vec2(120.0, 60.0));
    show(&mut sim);
    run(&mut sim, 3.0);
    // Long after the start.
    sim.world.resource_mut::<Nav>().tick += 5 * 1200;
    run(&mut sim, 2.0);
    (sim, units, [there, mill])
}

#[test]
fn a_band_lies_in_wait_between_a_mill_and_a_factory() {
    let (mut sim, _, [there, mill]) = with_convoys(12);
    run(&mut sim, 10.0);
    let squads = &mind(&mut sim).war.squads;
    let band = squads
        .iter()
        .find(|s| s.plan == Plan::Raid)
        .expect("a band");
    let middle = there.midpoint(mill);
    assert!(band.goal.distance(middle) < 100.0, "{}", band.goal);
    assert!(band.units.len() < 12, "somebody stays at home");
    run(&mut sim, 90.0);
    let truck = put(&mut sim, UnitKind::TRUCK, 1, 1, middle + vec2(0.0, 330.0));
    sim.send(Command::Go {
        units: truck.clone(),
        goal: there + vec2(0.0, 120.0),
        mode: Mode::Move,
    });
    run(&mut sim, 40.0);
    assert_eq!(alive(&sim, &truck), 0, "it does not get past them");
}

/// The ground at home is nothing special, so everybody soon drills and digs where there is more.
#[test]
fn it_goes_where_the_ground_is_rich() {
    let mut setup = Setup::default();
    setup.map.map = maps::find("plains").unwrap();
    setup.seed = 5;
    for seat in 0..2 {
        setup.seats[seat] = Seat::Machine(Level::Medium);
    }
    setup.convoys.fill(true);
    let mut sim = Scenario::Match(setup).start(Settings {
        threads: 2,
        nav_threads: 1,
        repeatable: true,
        ..Settings::default()
    });
    run(&mut sim, 270.0);
    let terrain = sim.world.resource::<Land>().terrain.clone();
    let pits = sim.world.resource::<pit::Pits>().0.clone();
    let mut houses = sim.world.query::<&Building>();
    for owner in 0..2 {
        let own = houses.iter(&sim.world).filter(|b| b.owner == owner);
        let wells = own.filter(|b| b.kind == BuildingKind::Refinery);
        let oil = wells.map(|b| terrain.oil(b.at)).fold(0.0, f32::max);
        let own = pits.iter().filter(|p| p.owner == owner);
        let ore = own.map(|p| p.rich).fold(0.0, f32::max);
        assert!(oil > 2.0 && ore > 1.4, "{owner}: oil {oil}, ore {ore}");
    }
}

#[test]
fn whoever_does_not_care_or_has_no_convoys_to_go_for_stays_at_home() {
    for tame in [true, false] {
        let (mut sim, _, _) = with_convoys(12);
        let mut convoys = sim.world.resource_mut::<convoy::Convoys>();
        if tame {
            convoys.tame[0] = true;
        } else {
            convoys.on.fill(false);
        }
        mind(&mut sim).war.squads.clear();
        let before = mind(&mut sim).raid.raids;
        run(&mut sim, 60.0);
        assert_eq!(mind(&mut sim).raid.raids, before);
    }
}

#[test]
fn guards_go_where_a_convoy_was_lost_and_come_back() {
    let (mut sim, _, _) = with_convoys(7);
    let at = vec2(1500.0, 2200.0);
    let tick = sim.world.resource::<Nav>().tick;
    let grave = convoy::Grave { owner: 0, at, tick };
    sim.world
        .resource_mut::<convoy::Convoys>()
        .graves
        .push(grave);
    run(&mut sim, 5.0);
    let guards = |sim: &mut Sim| {
        let squads = &mind(sim).war.squads;
        squads
            .iter()
            .find(|s| s.plan == Plan::Watch)
            .map(|s| s.goal)
    };
    assert!(guards(&mut sim).expect("guards").distance(at) < 100.0);
    run(&mut sim, 200.0);
    assert!(guards(&mut sim).is_none(), "nobody has come back there");
}

/// What it orders when it does this one step of its thinking.
fn ask(
    sim: &mut Sim,
    step: impl Fn(&mut Mind, &View, &mut Orders) + Send + Sync + 'static,
) -> Orders {
    let system = move |mut machine: ResMut<Machine>, view: View| {
        let mut orders = Orders::new();
        let mind = machine.minds[0].as_mut().expect("it plays");
        step(mind, &view, &mut orders);
        orders
    };
    sim.install(|world| world.run_system_once(system).expect("it runs"))
}

#[test]
fn it_goes_on_looking_after_it_has_found_somebody() {
    let (home, there) = (vec2(500.0, 500.0), vec2(2600.0, 2600.0));
    let list = [
        (BuildingKind::Headquarters, 0, home),
        (BuildingKind::Headquarters, 1, there),
    ];
    let mut sim = camp(24, &list);
    put(&mut sim, UnitKind::CAR, 0, 4, home + vec2(60.0, 60.0));
    run(&mut sim, 3.0);
    show(&mut sim);
    run(&mut sim, 3.0);
    assert_eq!(mind(&mut sim).senses.marks.len(), 1);
    let mut before = mind(&mut sim).war.scouts.clone();
    let mut trips = 0;
    for _ in 0..240 {
        run(&mut sim, 1.0);
        let now = mind(&mut sim).war.scouts.clone();
        trips += now.iter().filter(|s| !before.contains(s)).count();
        before = now;
    }
    assert!((2..=5).contains(&trips), "{trips} scouts in four minutes");
}

#[test]
fn who_is_out_comes_back_to_defend_the_base() {
    let (home, there) = (vec2(500.0, 1500.0), vec2(2700.0, 1500.0));
    let list = [
        (BuildingKind::Headquarters, 0, home),
        (BuildingKind::Headquarters, 1, there),
    ];
    let mut sim = camp(24, &list);
    let units = put(&mut sim, UnitKind::TANK, 0, 14, vec2(1700.0, 1500.0));
    show(&mut sim);
    run(&mut sim, 3.0);
    let tick = mind(&mut sim).senses.tick;
    mind(&mut sim).war.squads = vec![Squad {
        number: 1,
        units: units.clone(),
        plan: Plan::Attack,
        goal: there,
        since: tick,
        across: false,
    }];
    sim.send(Command::Go {
        units: units.clone(),
        goal: there,
        mode: Mode::Attack,
    });
    let foes = put(&mut sim, UnitKind::TANK, 1, 5, home + vec2(150.0, 0.0));
    run(&mut sim, 6.0);
    assert!(mind(&mut sim).war.threat.is_some());
    assert!(mind(&mut sim).war.squads.is_empty(), "nobody goes on");
    run(&mut sim, 120.0);
    assert_eq!(alive(&sim, &foes), 0, "the base is free again");
    assert!(alive(&sim, &units) >= 8);
}

#[test]
fn a_radar_car_follows_a_large_group_and_waits_at_home_otherwise() {
    let (home, there) = (vec2(500.0, 1500.0), vec2(2900.0, 1500.0));
    let list = [
        (BuildingKind::Headquarters, 0, home),
        (BuildingKind::Headquarters, 1, there),
    ];
    let mut sim = camp(24, &list);
    let units = put(&mut sim, UnitKind::TANK, 0, 12, vec2(1100.0, 1500.0));
    let car = put(&mut sim, eyes(), 0, 1, home + vec2(150.0, 0.0))[0];
    run(&mut sim, 3.0);
    let before = at(&sim, car).unwrap();
    assert!(before.distance(home) < 700.0, "nobody is out: {before}");
    let tick = mind(&mut sim).senses.tick;
    mind(&mut sim).war.squads = vec![Squad {
        number: 1,
        units: units.clone(),
        plan: Plan::Attack,
        goal: there,
        since: tick,
        across: false,
    }];
    sim.send(Command::Go {
        units: units.clone(),
        goal: vec2(1900.0, 1500.0),
        mode: Mode::Move,
    });
    run(&mut sim, 45.0);
    let places: Vec<Vec2> = units.iter().filter_map(|id| at(&sim, *id)).collect();
    let middle = places.iter().sum::<Vec2>() / places.len() as f32;
    let car = at(&sim, car).unwrap();
    assert!(middle.x > 1400.0, "{middle}");
    assert!(car.distance(middle) < 450.0, "{car} is not with {middle}");
    assert!(car.x < middle.x, "it stays behind them");
}

#[test]
fn a_few_are_enough_against_a_single_car() {
    let home = vec2(600.0, 700.0);
    let mut sim = camp(16, &[(BuildingKind::Headquarters, 0, home)]);
    let units = put(&mut sim, UnitKind::TANK, 0, 30, home + vec2(0.0, 850.0));
    put(&mut sim, UnitKind::CAR, 1, 1, home - vec2(0.0, 150.0));
    run(&mut sim, 6.0);
    assert!(mind(&mut sim).war.threat.is_some());
    let goes = |id: &&Entity| sim.world.get::<Order>(**id).unwrap().mode == Mode::Attack;
    let sent = units.iter().filter(goes).count();
    assert!((1..=8).contains(&sent), "{sent} of 30 go");
}

#[test]
fn it_fears_a_place_less_after_it_has_looked() {
    let (home, there) = (vec2(400.0, 400.0), vec2(1600.0, 1600.0));
    let list = [
        (BuildingKind::Headquarters, 0, home),
        (BuildingKind::Fundraising, 1, there),
    ];
    let mut sim = camp(16, &list);
    show(&mut sim);
    run(&mut sim, 5.0);
    let expected = |mind: &mut Mind| {
        let mark = mind.senses.marks[0];
        (mark.seen, mind.expected(&mark).strength())
    };
    let (seen, much) = expected(mind(&mut sim));
    assert_eq!(seen, 0, "nobody has been there");
    let scout = put(&mut sim, UnitKind::CAR, 0, 1, there - vec2(150.0, 0.0));
    run(&mut sim, 5.0);
    let (seen, little) = expected(mind(&mut sim));
    assert!(seen > 0 && little < much * 0.5, "{little} of {much}");
    // Whatever it has seen is out of date some time later.
    sim.world.despawn(scout[0]);
    mind(&mut sim).senses.marks[0].seen = 1;
    mind(&mut sim).senses.tick = 1 + (90.0 * TICKS) as u32;
    let (_, later) = expected(mind(&mut sim));
    assert!(later > much * 0.9, "{later} of {much}");
}

#[test]
fn it_gathers_on_the_side_of_the_enemy() {
    let (home, there) = (vec2(1400.0, 1400.0), vec2(200.0, 1400.0));
    let list = [
        (BuildingKind::Headquarters, 0, home),
        (BuildingKind::Headquarters, 1, there),
    ];
    let mut sim = camp(24, &list);
    run(&mut sim, 3.0);
    let first = mind(&mut sim).war.rally.unwrap();
    assert!(first.x > home.x, "towards the middle, as it knows nothing");
    // Fewer than it takes for an attack.
    let units = put(&mut sim, UnitKind::TANK, 0, 6, first);
    show(&mut sim);
    run(&mut sim, 130.0);
    let second = mind(&mut sim).war.rally.unwrap();
    assert!(second.x < home.x - 200.0, "{second}");
    for id in units {
        assert!(at(&sim, id).unwrap().distance(second) < 120.0);
    }
}

#[test]
fn nobody_waits_where_warships_shell_them() {
    let (home, there) = (vec2(1400.0, 1400.0), vec2(2900.0, 1400.0));
    let list = [
        (BuildingKind::Headquarters, 0, home),
        (BuildingKind::Headquarters, 1, there),
    ];
    let mut sim = camp(24, &list);
    show(&mut sim);
    run(&mut sim, 3.0);
    let first = mind(&mut sim).war.rally.unwrap();
    assert!(first.x > home.x);
    let tanks = put(&mut sim, UnitKind::TANK, 0, 6, first);
    let men = put(&mut sim, UnitKind::RIFLEMAN, 0, 6, first + vec2(0.0, 60.0));
    let ship = UnitKind::find(Chassis::Destroyer, "Shore").unwrap();
    let ship_at = |x: f32| {
        move |mind: &mut Mind, view: &View, orders: &mut Orders| {
            mind.look(view);
            mind.senses.foes = vec![Foe {
                id: Entity::PLACEHOLDER,
                kind: ship,
                owner: 1,
                at: vec2(x, 1400.0),
                tick: mind.senses.tick,
            }];
            mind.war.moves = mind.senses.tick;
            mind.gather(view, orders);
            mind.muster(view, orders);
        }
    };
    let reach = 1550.0;
    let orders = ask(&mut sim, ship_at(home.x + 1650.0));
    let second = mind(&mut sim).war.rally.unwrap();
    assert!(
        second.distance(vec2(home.x + 1650.0, 1400.0)) > reach,
        "{second}"
    );
    let mut sent: Vec<Entity> = Vec::new();
    for order in &orders {
        if let Command::Go { units, goal, mode } = order {
            assert_eq!((*goal, *mode), (second, Mode::Move));
            sent.extend(units);
        }
    }
    assert!(tanks.iter().chain(&men).all(|id| sent.contains(id)));

    // When the ship is gone they are in front of the base again.
    ask(&mut sim, ship_at(home.x + 9000.0));
    assert!(mind(&mut sim).war.rally.unwrap().x > home.x);
}

#[test]
fn nobody_goes_to_sea_while_the_base_is_attacked() {
    let mut sim = islands(vec2(250.0, 768.0), vec2(1280.0, 768.0));
    let sail = |alarmed: bool| {
        move |mind: &mut Mind, view: &View, orders: &mut Orders| {
            mind.look(view);
            mind.war.alarmed = alarmed;
            mind.sail(view, orders);
        }
    };
    let goes = |orders: &Orders| {
        let mut all = orders.iter();
        all.any(|o| matches!(o, Command::Ferry(ferry::Job::Go { .. })))
    };
    let orders = ask(&mut sim, sail(true));
    assert!(mind(&mut sim).sea.across);
    assert!(!goes(&orders), "they are needed at home");
    let orders = ask(&mut sim, sail(false));
    assert!(goes(&orders));
}

#[test]
fn damaged_vehicles_are_repaired_when_there_is_money() {
    let home = vec2(800.0, 800.0);
    let list = [
        (BuildingKind::Headquarters, 0, home),
        (BuildingKind::Barracks, 0, home - vec2(60.0, 0.0)),
    ];
    let mut sim = camp(16, &list);
    run(&mut sim, 3.0);
    let rally = mind(&mut sim).war.rally.unwrap();
    let units = put(&mut sim, UnitKind::TANK, 0, 3, rally);
    for id in &units {
        sim.world.get_mut::<Health>(*id).unwrap().0 *= 3;
        sim.world.get_mut::<Health>(*id).unwrap().0 /= 10;
    }
    run(&mut sim, 3.0);
    let mend = |mind: &mut Mind, view: &View, orders: &mut Orders| mind.mend(view, orders);
    let wants = |orders: &Orders| {
        let mut all = orders.iter();
        all.any(|o| matches!(o, Command::Make { kind, .. } if *kind == UnitKind::ENGINEER))
    };
    assert!(!wants(&ask(&mut sim, mend)), "without money that is dear");
    enrich(&mut sim, 3000.0);
    assert!(wants(&ask(&mut sim, mend)));

    put(&mut sim, UnitKind::ENGINEER, 0, 1, rally);
    let full = UnitKind::TANK.def().health as f32 * HEALTH_UNIT;
    let share = |sim: &Sim, id: Entity| sim.world.get::<Health>(id).unwrap().0 as f32 / full;
    run(&mut sim, 180.0);
    for id in &units {
        assert!(share(&sim, *id) > 0.9, "{}", share(&sim, *id));
        assert!(at(&sim, *id).unwrap().distance(rally) < 120.0, "back again");
    }
    let engineers = mind(&mut sim).free();
    assert_eq!(engineers.len(), 3, "an engineer is no soldier");
}

#[test]
fn each_rocket_goes_to_another_place() {
    use BuildingKind::*;
    let (home, first, second) = (
        vec2(500.0, 500.0),
        vec2(2000.0, 600.0),
        vec2(2000.0, 2000.0),
    );
    let list = [
        (Headquarters, 0, home),
        (VehicleFactory, 1, first),
        (VehicleFactory, 1, first + vec2(60.0, 0.0)),
        (VehicleFactory, 1, second),
        // Explosions do nothing to it, and it stands beside the crater.
        (Bunker, 0, first - vec2(180.0, 0.0)),
    ];
    let mut sim = camp(24, &list);
    show(&mut sim);
    run(&mut sim, 3.0);
    let launch = |later: u32| {
        move |mind: &mut Mind, view: &View, orders: &mut Orders| {
            mind.senses.tick = 20_000 + later;
            view.tasks.ready[0].store(1, Relaxed);
            mind.launch(view, orders);
        }
    };
    let place = |orders: Orders| match orders[..] {
        [] => None,
        [Command::Launch { at, .. }] => Some(at),
        _ => panic!("one at a time"),
    };
    let hit = |at: Option<Vec2>, place: Vec2| at.is_some_and(|at| at.distance(place) < 80.0);
    assert!(hit(place(ask(&mut sim, launch(0))), first));
    assert!(hit(place(ask(&mut sim, launch(40))), second));
    assert_eq!(place(ask(&mut sim, launch(80))), None, "all is on its way");
    assert!(
        hit(place(ask(&mut sim, launch(1200))), first),
        "it still stands"
    );
}

#[test]
fn a_peace_lasts_a_while() {
    let list = [
        (BuildingKind::Headquarters, 0, vec2(300.0, 300.0)),
        (BuildingKind::Headquarters, 1, vec2(1700.0, 1700.0)),
    ];
    let mut sim = camp(16, &list);
    let outcome = &mut *sim.world.resource_mut::<outcome::Outcome>();
    (outcome.counts, outcome.played) = (true, 0b11);
    run(&mut sim, 3.0);
    // He was strong once.
    mind(&mut sim).senses.peak[1] = 500.0;
    let pact = Pact::Peace;
    let offer = nation::Job::Offer {
        owner: 1,
        to: 0,
        pact,
    };
    sim.send(Command::Nation(offer));
    let stance = |sim: &Sim| sim.world.resource::<Relations>().stance(0, 1);
    run(&mut sim, 5.0);
    assert_eq!(stance(&sim), Stance::Peace);
    run(&mut sim, 200.0);
    assert_eq!(stance(&sim), Stance::Peace);
    let peak = mind(&mut sim).senses.peak[1];
    assert!(peak < 260.0, "{peak} of 500 is remembered");
    run(&mut sim, 80.0);
    assert_eq!(stance(&sim), Stance::War, "only one side can win");
}

#[test]
fn fighters_go_for_aircraft_near_the_base() {
    let home = vec2(1500.0, 1500.0);
    let mut sim = camp(24, &[(BuildingKind::Headquarters, 0, home)]);
    let find = |chassis, role| UnitKind::find(chassis, role).unwrap();
    let fighter = find(Chassis::Jet, "AA");
    let fighters = put(&mut sim, fighter, 0, 3, home + vec2(80.0, 0.0));
    let mut foe = base::unit(find(Chassis::Vtol, "AG"), 1, home + vec2(600.0, 0.0), 0.0);
    foe.height = Height {
        now: 100.0,
        last: 100.0,
    };
    let foe = sim.world.spawn(foe).id();
    run(&mut sim, 1.0);
    let orders = ask(&mut sim, |mind, view, orders| {
        mind.look(view);
        mind.fly(orders);
        assert_eq!(mind.fighters_wanted(), 1);
    });
    let sent = orders.iter().find_map(|o| match o {
        Command::Attack { units, target } if *target == Target::Unit(foe) => Some(units.clone()),
        _ => None,
    });
    let sent = sent.expect("somebody goes");
    assert_eq!(sent.len(), 2);
    assert!(sent.iter().all(|id| fighters.contains(id)));
}

#[test]
fn it_makes_bombers_for_its_hangars() {
    use BuildingKind::*;
    let home = vec2(800.0, 800.0);
    let field = vec2(1100.0, 1100.0);
    let mut sim = camp(16, &[(Headquarters, 0, home)]);
    let airfield = [
        (Runway, 0, field, 0.0),
        (AerialFactory, 0, field + vec2(-60.0, 90.0), 0.0),
        (Hangar, 0, field + vec2(20.0, 80.0), 0.0),
    ];
    sim.install(|world| scenario::build_turned(world, &airfield));
    run(&mut sim, 3.0);
    assert!(!mind(&mut sim).has_bombers(), "that takes research");
    enrich(&mut sim, 5000.0);
    let nations = &mut *sim.world.resource_mut::<nation::Nations>();
    nations.side[0].done |= Perk::HEAVY_AIRFRAMES.bit();
    let mut bombers = 0;
    for _ in 0..12 {
        let orders = ask(&mut sim, |mind, view, orders| {
            mind.senses.tick = (420.0 * TICKS) as u32;
            mind.economy.spent = [0.0, 1e6];
            mind.produce(view, orders);
            assert!(mind.has_bombers());
        });
        let made = orders.iter().filter(
            |o| matches!(o, Command::Make { kind, .. } if kind.def().class == Class::Bomber),
        );
        let made = made.count();
        assert!(made <= 1, "there is one hangar");
        bombers += made;
    }
    assert!(bombers >= 2, "{bombers} of 12");
    // The chips are for the silo, which is not finished.
    let orders = ask(&mut sim, |mind, view, orders| {
        let mut site = mind.senses.houses[0];
        (site.b.kind, site.b.done, site.b.stock) = (MissileSilo, false, [0; 3]);
        mind.senses.houses.push(site);
        for _ in 0..12 {
            mind.produce(view, orders);
        }
    });
    let bomber =
        |o: &Command| matches!(o, Command::Make { kind, .. } if kind.def().class == Class::Bomber);
    assert!(!orders.iter().any(bomber));
}

#[test]
fn an_ally_gets_help_and_the_helpers_come_home() {
    let (home, friend) = (vec2(500.0, 600.0), vec2(1900.0, 600.0));
    let list = [
        (BuildingKind::Headquarters, 0, home),
        (BuildingKind::Headquarters, 1, friend),
    ];
    let mut sim = camp(20, &list);
    sim.world
        .resource_mut::<Relations>()
        .set(0, 1, Stance::Allied);
    let units = put(&mut sim, UnitKind::TANK, 0, 28, home + vec2(200.0, 0.0));
    let foes = put(&mut sim, UnitKind::TANK, 2, 6, friend + vec2(150.0, 0.0));
    run(&mut sim, 8.0);
    let squads = &mind(&mut sim).war.squads;
    assert_eq!(squads.len(), 1);
    assert_eq!(squads[0].plan, Plan::Aid);
    assert!(squads[0].units.len() <= 14, "the others keep watch");
    run(&mut sim, 150.0);
    assert_eq!(alive(&sim, &foes), 0, "he is safe");
    run(&mut sim, 120.0);
    assert!(mind(&mut sim).war.squads.is_empty());
    for p in units.iter().filter_map(|id| at(&sim, *id)) {
        assert!(p.distance(home) < 700.0, "{p}");
    }
}

/// The match has been going on for so long.
fn late(sim: &mut Sim, minutes: f32) {
    sim.world.resource_mut::<Nav>().tick = (minutes * 60.0 * TICKS) as u32;
}

/// A base of nine houses against somebody far away, in a match that somebody can win.
fn siege() -> (Sim, Vec<Entity>) {
    let home = vec2(500.0, 500.0);
    let mut list = vec![
        (BuildingKind::Headquarters, 0, home),
        (BuildingKind::Headquarters, 1, vec2(2600.0, 2600.0)),
    ];
    let place = |i: i32| home + vec2((i % 4) as f32 * 60.0 - 90.0, (i / 4) as f32 * 160.0 - 80.0);
    list.extend((0..8).map(|i| (BuildingKind::Barracks, 0, place(i))));
    list.push((BuildingKind::Storage, 0, home + vec2(-300.0, 0.0)));
    let mut sim = camp(24, &list);
    let outcome = &mut *sim.world.resource_mut::<outcome::Outcome>();
    (outcome.counts, outcome.played) = (true, 0b11);
    late(&mut sim, 8.0);
    run(&mut sim, 5.0);
    let mut all = sim.world.query::<(Entity, &Building)>();
    let all = all.iter(&sim.world);
    let houses = all.filter(|(_, b)| b.owner == 0 && b.kind == BuildingKind::Barracks);
    let houses = houses.map(|h| h.0).collect();
    (sim, houses)
}

fn raze(sim: &mut Sim, houses: &[Entity]) {
    for id in houses {
        sim.world.get_mut::<Health>(*id).unwrap().0 = 0;
    }
}

#[test]
fn whoever_has_lost_gives_up() {
    let (mut sim, houses) = siege();
    let is_out = |sim: &Sim| sim.world.resource::<outcome::Outcome>().is_out(0);
    run(&mut sim, 60.0);
    assert!(!is_out(&sim), "it only has no money");
    raze(&mut sim, &houses[1..]);
    run(&mut sim, 30.0);
    assert!(!is_out(&sim), "not in the first moment");
    run(&mut sim, 40.0);
    assert!(is_out(&sim));
    let outcome = *sim.world.resource::<outcome::Outcome>();
    assert_eq!(outcome.winners, 0b10);
    let news = &sim.world.resource::<nation::Nations>().news;
    let told = |n: &&(u32, u8, nation::News)| n.1 == 1 && n.2 == nation::News::Out { by: 0 };
    assert_eq!(news.iter().filter(told).count(), 1);
}

/// Money is of no use to whoever has nobody left to build something.
#[test]
fn the_rich_give_up_as_well_when_nobody_is_left() {
    let (mut sim, mut houses) = siege();
    let mut all = sim.world.query::<(Entity, &Building)>();
    let head = |b: &Building| b.owner == 0 && b.kind == BuildingKind::Headquarters;
    houses.extend(all.iter(&sim.world).filter(|h| head(h.1)).map(|h| h.0));
    raze(&mut sim, &houses);
    let mut all = sim.world.query::<(Entity, &Unit)>();
    let units = all.iter(&sim.world).filter(|(_, u)| u.owner == 0);
    let units: Vec<Entity> = units.map(|u| u.0).collect();
    units.into_iter().for_each(|id| {
        sim.world.despawn(id);
    });
    enrich(&mut sim, 5000.0);
    run(&mut sim, 70.0);
    assert!(sim.world.resource::<outcome::Outcome>().is_out(0));
}

#[test]
fn nobody_gives_up_who_has_an_army_or_a_friend() {
    let is_out = |sim: &Sim| sim.world.resource::<outcome::Outcome>().is_out(0);
    let (mut sim, houses) = siege();
    put(&mut sim, UnitKind::TANK, 0, 12, vec2(620.0, 620.0));
    raze(&mut sim, &houses[1..]);
    run(&mut sim, 90.0);
    assert!(!is_out(&sim), "twelve tanks can still win");

    let (mut sim, houses) = siege();
    let relations = &mut *sim.world.resource_mut::<Relations>();
    relations.friends[0] |= 1 << 2;
    relations.friends[2] |= 1 << 0;
    sim.world.resource_mut::<outcome::Outcome>().played |= 1 << 2;
    let ally = (BuildingKind::Headquarters, 2, vec2(500.0, 2600.0));
    sim.install(|world| build(world, &[ally]));
    raze(&mut sim, &houses[1..]);
    run(&mut sim, 90.0);
    assert!(!is_out(&sim), "a friend may help");
}

#[test]
fn it_digs_in_on_the_side_of_the_enemy() {
    let (home, there) = (vec2(800.0, 800.0), vec2(2800.0, 2800.0));
    let list = [
        (BuildingKind::Headquarters, 0, home),
        (BuildingKind::Barracks, 0, home - vec2(60.0, 0.0)),
        (BuildingKind::Headquarters, 1, there),
    ];
    let mut sim = camp(24, &list);
    show(&mut sim);
    late(&mut sim, 6.0);
    let men = put(&mut sim, UnitKind::RIFLEMAN, 0, 20, home + vec2(60.0, 60.0));
    put(&mut sim, sapper(), 0, 2, home + vec2(60.0, 40.0));
    run(&mut sim, 2.0);
    enrich(&mut sim, 400.0);
    run(&mut sim, 200.0);

    let front = (there - home).normalize();
    let walls: Vec<Vec2> = mind(&mut sim).senses.walls.iter().map(|w| w.b.at).collect();
    assert!(walls.len() >= 12, "{} pieces of wall", walls.len());
    for at in &walls {
        assert!((*at - home).normalize().dot(front) > 0.7, "{at}");
    }
    let trenches = &sim.world.resource::<works::trench::Trenches>().0;
    let done: Vec<_> = trenches.iter().filter(|t| t.is_done()).copied().collect();
    assert!(!done.is_empty(), "{} trenches", trenches.len());
    let inside = men.iter().filter(|id| {
        let at = at(&sim, **id).unwrap();
        done.iter().any(|t| t.distance(at) < 4.0)
    });
    assert!(inside.count() >= 4);
    let mines = &sim.world.resource::<mines::Mines>().all;
    assert!(mines.len() >= 8, "{} mines", mines.len());
    for mine in mines {
        let far = walls.iter().map(|w| w.distance(mine.at));
        assert!(far.fold(f32::MAX, f32::min) > 20.0, "before the walls");
        assert!(mine.at.distance(there) < home.distance(there));
    }
    // There is still a way in and out everywhere.
    let map = &sim.world.resource::<Nav>().map;
    let region = map.region(vec2(2000.0, 2000.0));
    assert!(region.is_some());
    for id in &men {
        assert_eq!(map.region(at(&sim, *id).unwrap()), region);
    }
    let posted = mind(&mut sim).forts.posted.len();
    assert_eq!(mind(&mut sim).free().len(), 20 - posted, "they stay there");
}

#[test]
fn nobody_digs_in_against_an_enemy_across_the_sea() {
    let mut sim = islands(vec2(250.0, 768.0), vec2(1280.0, 768.0));
    let orders = ask(&mut sim, |mind, view, orders| {
        mind.look(view);
        mind.senses.tick = (12.0 * 60.0 * TICKS) as u32;
        mind.sail(view, &mut Orders::new());
        assert!(mind.sea.across);
        mind.fortify(view, orders);
    });
    assert!(orders.is_empty());
}

/// The first unit with orders to attack this one, and how many go together.
fn hunters(orders: &Orders, prey: Entity) -> Vec<Entity> {
    let hunts = orders.iter().find_map(|o| match o {
        Command::Attack { units, target } if *target == Target::Unit(prey) => Some(units.clone()),
        _ => None,
    });
    hunts.unwrap_or_default()
}

#[test]
fn submarines_hunt_ships_and_leave_the_fleet_alone() {
    let (home, there) = (vec2(250.0, 768.0), vec2(1280.0, 768.0));
    let mut sim = islands(home, there);
    let sub = UnitKind::all().find(|k| is_sub(*k)).unwrap();
    let ship = UnitKind::find(Chassis::CargoShip, "Cargo").unwrap();
    let subs = put(&mut sim, sub, 0, 1, vec2(520.0, 700.0));
    let more = put(&mut sim, sub, 0, 1, vec2(520.0, 800.0));
    let prey = put(&mut sim, ship, 1, 1, vec2(800.0, 500.0))[0];
    let see = move |mind: &mut Mind, view: &View| {
        mind.look(view);
        mind.senses.tick = (12.0 * 60.0 * TICKS) as u32;
        let foe = Foe {
            id: prey,
            kind: ship,
            owner: 1,
            at: vec2(800.0, 500.0),
            tick: mind.senses.tick,
        };
        mind.senses.foes = vec![foe];
        mind.sea.across = true;
    };
    let orders = ask(&mut sim, move |mind, view, orders| {
        see(mind, view);
        mind.dive(view, orders);
    });
    let sent = hunters(&orders, prey);
    assert_eq!(sent.len(), 2);
    assert!(sent.contains(&subs[0]) && sent.contains(&more[0]));

    // It makes some when there are ships to sink, and none otherwise.
    enrich(&mut sim, 5000.0);
    let makes = |orders: &Orders| {
        let mut all = orders.iter();
        all.any(|o| matches!(o, Command::Make { kind, .. } if is_sub(*kind)))
    };
    sim.world.despawn(subs[0]);
    let make = move |ships: bool| {
        move |mind: &mut Mind, view: &View, orders: &mut Orders| {
            see(mind, view);
            if !ships {
                mind.senses.foes.clear();
            }
            mind.sea.spent = 0.0;
            mind.economy.spent = [0.0, 1e6];
            mind.production = Default::default();
            // The first look only finds out what there is to choose from.
            mind.produce(view, &mut Orders::new());
            mind.sea.spent = 0.0;
            mind.produce(view, orders);
        }
    };
    assert!(makes(&ask(&mut sim, make(true))));
    assert!(!makes(&ask(&mut sim, make(false))));
}

#[test]
fn planes_move_to_a_carrier_off_the_coast_of_the_enemy() {
    let (home, there) = (vec2(300.0, 1536.0), vec2(2770.0, 1536.0));
    let mut sim = islands_in(24, home, there);
    let ship = put(&mut sim, carrier(), 0, 1, vec2(560.0, 1536.0))[0];
    let bomber = UnitKind::find(Chassis::Jet, "AG").unwrap();
    let planes = put(&mut sim, bomber, 0, 4, home + vec2(60.0, 60.0));
    let go = |orders: &Orders| {
        orders.iter().find_map(|o| match o {
            Command::Go { units, goal, .. } if units.contains(&ship) => Some(*goal),
            _ => None,
        })
    };
    let step = |mind: &mut Mind, view: &View, orders: &mut Orders| {
        mind.look(view);
        // As if they lived at the base.
        let seat = mind.senses.houses[0].id;
        let planes = mind.senses.men.iter_mut().filter(|m| m.kind.flies());
        planes.for_each(|m| (m.berth, m.height) = (Some(seat), 0.0));
        mind.navy.due = 0;
        mind.dive(view, orders);
        mind.sail(view, orders);
    };
    let orders = ask(&mut sim, step);
    let station = go(&orders).expect("it leaves");
    assert!(station.distance(there) > 1300.0 && station.distance(there) < 2000.0);
    assert!(!orders.iter().any(|o| matches!(o, Command::Home { .. })));
    sim.world.get_mut::<Pos>(ship).unwrap().0 = station;
    let orders = ask(&mut sim, step);
    assert_eq!(go(&orders), None, "it is there");
    let moved = orders.iter().find_map(|o| match o {
        Command::Home { units, near } if *near == Some(ship) => Some(units.clone()),
        _ => None,
    });
    let mut moved = moved.expect("planes come");
    moved.sort();
    let mut planes = planes;
    planes.sort();
    assert_eq!(moved, planes);
}

/// A base with a runway and a plane that waits for people, and houses of an enemy far away.
fn drop_zone(guards: usize) -> (Sim, Vec<Entity>, Vec2) {
    use BuildingKind::*;
    let (home, field, there) = (vec2(700.0, 700.0), vec2(900.0, 900.0), vec2(2700.0, 2700.0));
    let mut sim = camp(24, &[(Headquarters, 0, home), (Refinery, 1, there)]);
    let airfield = [
        (Runway, 0, field, 0.0),
        (AerialFactory, 0, field + vec2(-60.0, 90.0), 0.0),
        (Parking, 0, field + vec2(-10.0, 66.0), 0.0),
    ];
    sim.install(|world| scenario::build_turned(world, &airfield));
    put(&mut sim, lifter(), 0, 1, field + vec2(-10.0, 66.0));
    let men = put(
        &mut sim,
        UnitKind::RIFLEMAN,
        0,
        24,
        field + vec2(20.0, 150.0),
    );
    put(&mut sim, UnitKind::TANK, 1, guards, there + vec2(60.0, 0.0));
    show(&mut sim);
    (sim, men, there)
}

/// So many seconds in which somebody looks at the place all the time.
fn watch(sim: &mut Sim, seconds: u32) {
    for _ in 0..seconds {
        run(sim, 1.0);
        let senses = &mut mind(sim).senses;
        let tick = senses.tick;
        senses.marks.iter_mut().for_each(|m| m.seen = tick);
    }
}

#[test]
fn paratroopers_jump_where_nobody_stands_guard() {
    let (mut sim, men, there) = drop_zone(0);
    watch(&mut sim, 5);
    let mut seconds = 0;
    while mind(&mut sim).drops.made == 0 {
        watch(&mut sim, 5);
        seconds += 5;
        assert!(seconds < 400, "nobody has jumped");
    }
    let near = |sim: &Sim| {
        let at = men.iter().filter_map(|id| at(sim, *id));
        at.filter(|p| p.distance(there) < 250.0).count()
    };
    assert!(near(&sim) >= 10, "{} are there", near(&sim));
    let squads = &mind(&mut sim).war.squads;
    assert!(squads.iter().any(|s| s.across && s.units.len() >= 10));
    // Somebody stays at home, and the plane comes back.
    assert!(near(&sim) <= 16);
    run(&mut sim, 120.0);
    let mut planes = sim.world.query::<(&Unit, &Pos)>();
    let planes = planes.iter(&sim.world).filter(|(u, _)| u.kind == lifter());
    let planes: Vec<Vec2> = planes.map(|p| p.1.0).collect();
    assert_eq!(planes.len(), 1);
    assert!(planes[0].distance(there) > 1500.0);
}

#[test]
fn nobody_jumps_among_tanks_or_into_the_unknown() {
    let boards = |orders: &Orders| {
        let mut all = orders.iter();
        all.any(|o| matches!(o, Command::Board { .. }))
    };
    let jump = |known: bool| {
        move |mind: &mut Mind, view: &View, orders: &mut Orders| {
            mind.look(view);
            let tick = mind.senses.tick;
            let marks = &mut mind.senses.marks;
            marks
                .iter_mut()
                .for_each(|m| m.seen = if known { tick } else { 0 });
            mind.jump(view, orders);
        }
    };
    let (mut sim, _, there) = drop_zone(0);
    run(&mut sim, 3.0);
    assert!(!boards(&ask(&mut sim, jump(false))), "nobody has looked");
    let wish = mind(&mut sim).drops.wish.expect("somebody shall look");
    assert!(wish.distance(there) < 10.0);
    assert!(boards(&ask(&mut sim, jump(true))));

    let (mut sim, _, there) = drop_zone(12);
    run(&mut sim, 3.0);
    let seen = move |mind: &mut Mind, view: &View, orders: &mut Orders| {
        mind.look(view);
        let tick = mind.senses.tick;
        mind.senses.marks.iter_mut().for_each(|m| m.seen = tick);
        let tanks = view.units.iter().filter(|u| u.1.owner == 1);
        for (id, unit, ..) in tanks {
            // A look at them, as from a scout.
            mind.senses.meet(Foe {
                id,
                kind: unit.kind,
                owner: 1,
                at: there,
                tick,
            });
        }
        mind.jump(view, orders);
    };
    assert!(!boards(&ask(&mut sim, seen)), "twelve tanks wait there");
}

#[test]
fn they_come_down_out_of_reach_of_guns_against_aircraft() {
    let (mut sim, _, there) = drop_zone(0);
    let gun = (BuildingKind::AntiAir, 1, there + vec2(60.0, 0.0));
    sim.install(|world| build(world, &[gun]));
    show(&mut sim);
    run(&mut sim, 3.0);
    let orders = ask(&mut sim, move |mind, view, orders| {
        mind.look(view);
        let tick = mind.senses.tick;
        mind.senses.marks.iter_mut().for_each(|m| m.seen = tick);
        mind.jump(view, orders);
        let mut mix = Mix::default();
        mix.add(&Punch::of_unit(UnitKind::RIFLEMAN), 16.0);
        let men = mind.senses.men.iter();
        let planes: Vec<Entity> = men.filter(|m| m.kind == lifter()).map(|m| m.id).collect();
        let (place, goal) = mind.unguarded(view, &mix, &planes).expect("a place");
        assert!(place.distance(gun.2) > 700.0, "{place}");
        assert!(place.distance(goal) < 1000.0);
    });
    assert!(orders.iter().any(|o| matches!(o, Command::Board { .. })));
}

#[test]
fn it_saves_for_a_carrier_when_it_has_planes_for_it() {
    let (home, there) = (vec2(300.0, 1536.0), vec2(2770.0, 1536.0));
    let mut sim = islands_in(24, home, there);
    let factory = (BuildingKind::VehicleFactory, 0, home - vec2(0.0, 90.0));
    sim.install(|world| build(world, &[factory]));
    let bomber = UnitKind::find(Chassis::Jet, "AG").unwrap();
    put(&mut sim, bomber, 0, 4, home + vec2(60.0, 60.0));
    let make = |mind: &mut Mind, view: &View, orders: &mut Orders| {
        mind.look(view);
        mind.senses.tick = (20.0 * 60.0 * TICKS) as u32;
        mind.sea.across = true;
        mind.economy.saves = 0;
        // The fleet and the planes have had their share.
        (mind.sea.spent, mind.air.spent) = (1e6, 1e6);
        mind.economy.spent = [0.0, 1e5];
        mind.produce(view, orders);
    };
    let count = |orders: &Orders, sails: bool| {
        let made = orders.iter().filter(|o| match o {
            Command::Make { kind, .. } => (*kind == carrier()) == sails,
            _ => false,
        });
        made.count()
    };
    let price = f64::from(carrier().def().cost.money);
    enrich(&mut sim, price - 100.0);
    let orders = ask(&mut sim, make);
    assert_eq!(count(&orders, true) + count(&orders, false), 0, "it saves");
    enrich(&mut sim, price + 20.0);
    let orders = ask(&mut sim, make);
    assert_eq!(count(&orders, true), 1);
    // Now that it is ordered, the others get something again.
    enrich(&mut sim, 5000.0);
    let orders = ask(&mut sim, move |mind, view, orders| {
        mind.senses.men.retain(|m| !m.kind.flies());
        make(mind, view, orders);
    });
    assert!(count(&orders, false) > 0);
}

/// Whatever stands around the factory, planes have to get from it to the runway and to their places.
#[test]
fn its_planes_reach_the_runway_and_their_places() {
    use BuildingKind::*;
    let home = vec2(1000.0, 1000.0);
    let crowded = [
        (Headquarters, 0, home),
        (AerialFactory, 0, home + vec2(0.0, 150.0)),
        (Storage, 0, home + vec2(70.0, 150.0)),
        (Bunker, 0, home + vec2(0.0, 215.0)),
    ];
    for list in [&crowded[..2], &crowded[..]] {
        let mut sim = camp(16, list);
        run(&mut sim, 1.0);
        for kind in [Runway, Parking, Parking] {
            let look = move |mind: &mut Mind, view: &View, orders: &mut Orders| {
                mind.look(view);
                // Only a few places are tried in one go.
                if let Some(at) = (0..200).find_map(|_| mind.site(view, kind)) {
                    orders.push(Command::Build {
                        kind,
                        owner: 0,
                        at,
                        angle: 0.0,
                    });
                }
            };
            let orders = ask(&mut sim, look);
            let Some(Command::Build { at, .. }) = orders.first() else {
                panic!("no place for a {kind:?}");
            };
            let at = *at;
            sim.install(|world| scenario::build_turned(world, &[(kind, 0, at, 0.0)]));
            run(&mut sim, 1.0);
        }
        let factory = {
            let mut all = sim.world.query::<(Entity, &Building)>();
            let mut all = all.iter(&sim.world);
            all.find(|b| b.1.kind == AerialFactory).expect("it").0
        };
        let fields = sim.world.resource::<airfield::Airfields>();
        assert_eq!(fields.room_at(factory, Class::LightPlane), 2);
    }
}

#[test]
fn steel_goes_to_the_yard_first_while_a_carrier_waits_for_it() {
    let (home, there) = (vec2(300.0, 1536.0), vec2(2770.0, 1536.0));
    let mut sim = islands_in(24, home, there);
    enrich(&mut sim, 1000.0);
    let look = |mind: &mut Mind, view: &View, orders: &mut Orders| {
        mind.look(view);
        mind.keep_up(view, orders);
    };
    let first = |orders: &Orders| {
        orders.iter().find_map(|o| match o {
            Command::Works(works::Job::First { on, .. }) => Some(*on),
            _ => None,
        })
    };
    let orders = ask(&mut sim, look);
    assert_eq!(first(&orders), None);
    fn queue(sim: &mut Sim) -> &mut Vec<UnitKind> {
        let economy = sim.world.resource_mut::<economy::Economy>();
        &mut economy.into_inner().side[0].queue
    }
    queue(&mut sim).push(carrier());
    let orders = ask(&mut sim, look);
    assert_eq!(first(&orders), Some(true));
    orders.into_iter().for_each(|o| sim.send(o));
    run(&mut sim, 0.2);
    queue(&mut sim).clear();
    let orders = ask(&mut sim, look);
    assert_eq!(first(&orders), Some(false), "it has been begun");
}

/// Two machines with the sea between them, on a map of so many kilometres.
fn strait(size: i32) -> Sim {
    strait_of(Level::Medium, size)
}

fn strait_of(level: Level, size: i32) -> Sim {
    let mut setup = Setup::default();
    setup.map.map = maps::find("strait").unwrap();
    setup.map.size = size;
    for seat in 0..2 {
        setup.seats[seat] = Seat::Machine(level);
    }
    setup.fit();
    Scenario::Match(setup).start(Settings {
        threads: 2,
        nav_threads: 1,
        repeatable: true,
        ..Settings::default()
    })
}

/// Own ships that fight, on the water or under it.
fn fleet(sim: &mut Sim, dive: bool) -> Vec<(Entity, Vec2)> {
    let mut all = sim.world.query::<(Entity, &Unit, &Pos)>();
    let all = all.iter(&sim.world).filter(|(_, u, _)| {
        let ship = u.owner == 0 && u.kind.sails() && u.kind.fights();
        ship && is_sub(u.kind) == dive
    });
    all.map(|(id, _, p)| (id, p.0)).collect()
}

/// Against an equal fleet it is a matter of luck who loses the sea for the rest of the match. An easy one that sailed at
/// once stood before every harbour after a minute.
#[test]
fn the_first_fleet_does_not_look_for_an_even_fight() {
    // An easy one has only half of them.
    for (level, count) in [(Level::Easy, 4), (Level::Medium, 7)] {
        let mut sim = strait_of(level, 4);
        let ships = fleet(&mut sim, false);
        assert_eq!(ships.len(), count, "{level:?}");
        run(&mut sim, 40.0);
        for (id, from) in ships {
            let far = at(&sim, id).expect("nobody has shot at it").distance(from);
            assert!(far < 300.0, "{level:?} {far}");
        }
    }
}

#[test]
fn ships_and_submarines_hold_the_harbour_together() {
    let mut sim = strait(4);
    run(&mut sim, 2.0);
    let ships = fleet(&mut sim, false);
    let middle = ships.iter().map(|s| s.1).sum::<Vec2>() / ships.len() as f32;
    let mut foes = sim.world.query::<(&Unit, &Pos)>();
    let foes = foes
        .iter(&sim.world)
        .filter(|(u, _)| u.owner == 1 && u.kind.sails());
    let foes: Vec<Vec2> = foes.map(|(_, p)| p.0).collect();
    let there = foes.iter().sum::<Vec2>() / foes.len() as f32;
    let kind = UnitKind::find(Chassis::Destroyer, "Shore").unwrap();
    let place = middle + (there - middle).normalize() * 1000.0;
    put(&mut sim, kind, 1, 1, place);
    run(&mut sim, 6.0);
    let boats = fleet(&mut sim, true);
    assert!(!boats.is_empty());
    for (id, _) in fleet(&mut sim, false).into_iter().chain(boats) {
        // Whoever has him in range already stays there.
        let shoots = sim.world.get::<Gun>(id).unwrap().target().is_some();
        let order = sim.world.get::<Order>(id).unwrap();
        let goes = order.mode == Mode::Attack && order.goal.distance(place) < 300.0;
        assert!(shoots || goes, "{:?} {:?}", order.goal, order.mode);
    }
}

/// Destroyers off the coast shell the yard and every truck, and nothing on land reaches them.
#[test]
fn a_siege_from_the_sea_is_broken_with_submarines() {
    let mut sim = strait(4);
    run(&mut sim, 2.0);
    sim.world.resource_mut::<Rules>().machine[1] = false;
    let lost = fleet(&mut sim, false)
        .into_iter()
        .chain(fleet(&mut sim, true));
    let lost: Vec<(Entity, Vec2)> = lost.collect();
    let middle = lost.iter().map(|s| s.1).sum::<Vec2>() / lost.len() as f32;
    lost.iter().for_each(|s| assert!(sim.world.despawn(s.0)));
    let mut all = sim.world.query::<&mut Building>();
    let mut all = all.iter_mut(&mut sim.world);
    let yard = all.find(|b| b.owner == 0 && b.kind == BuildingKind::Shipyard);
    let mut yard = yard.unwrap();
    // What it has by the time the first battle is over.
    yard.stock = [60, 40, 24];
    let yard = yard.at;
    enrich(&mut sim, 300.0);
    let place = yard + (middle - yard).normalize() * 450.0;
    let sea = &sim.world.resource::<Sea>().0.map;
    let place = sea.nearest_free(place, None, 200).unwrap();
    let kind = UnitKind::find(Chassis::Destroyer, "Shore").unwrap();
    let ships = put(&mut sim, kind, 1, 2, place);
    run(&mut sim, 15.0);
    assert!(mind(&mut sim).is_besieged());
    let cargo = |sim: &mut Sim| {
        let mut all = sim.world.query::<&Unit>();
        let all = all.iter(&sim.world);
        all.filter(|u| u.owner == 0 && u.kind.sails() && !u.kind.fights())
            .count()
    };
    let before = cargo(&mut sim);
    for _ in 0..30 {
        run(&mut sim, 10.0);
        if ships.iter().all(|id| at(&sim, *id).is_none()) {
            assert!(cargo(&mut sim) <= before, "they would only be sunk");
            return;
        }
    }
    let boats = fleet(&mut sim, true).len();
    panic!("they are still there after five minutes, against {boats} submarines");
}

/// Once two submarines before a yard sank ninety cargo ships in half an hour, and nobody looked for them.
#[test]
fn submarines_that_lie_in_wait_are_searched_for() {
    let mut sim = strait(4);
    run(&mut sim, 2.0);
    sim.world.resource_mut::<Rules>().machine[1] = false;
    let boats = fleet(&mut sim, true);
    assert_eq!(boats.len(), 2);
    let cargo = |sim: &mut Sim| {
        let mut all = sim.world.query::<(Entity, &Unit, &Pos)>();
        let all = all.iter(&sim.world);
        let mut all = all.filter(|(_, u, _)| u.owner == 0 && u.kind.sails() && !u.kind.fights());
        all.next().map(|(id, _, p)| (id, p.0))
    };
    let (ship, place) = cargo(&mut sim).unwrap();
    run(&mut sim, 11.0);
    assert!(!mind(&mut sim).is_blocked());
    assert!(sim.world.despawn(ship));
    run(&mut sim, 21.0);
    assert!(mind(&mut sim).is_blocked());
    let mut all = sim.world.query::<(Entity, &Unit)>();
    let all = all.iter(&sim.world);
    let all = all.filter(|(_, u)| u.owner == 0 && hears(u.kind));
    let hunters: Vec<Entity> = all.map(|(id, _)| id).collect();
    assert_eq!(hunters.len(), 2);
    for id in hunters.into_iter().chain(boats.iter().map(|b| b.0)) {
        let order = sim.world.get::<Order>(id).unwrap();
        let far = order.goal.distance(place);
        assert!(far < 300.0, "{:?} {place:?}", order.goal);
    }
}

/// The fleet is lost, and two submarines wait where the ships come out. Nobody tells it that they are there. Once 27
/// corvettes left a yard one by one, and none of them has hit anybody.
#[test]
fn destroyers_get_rid_of_submarines_before_the_yard() {
    let mut sim = strait(4);
    run(&mut sim, 2.0);
    sim.world.resource_mut::<Rules>().machine[1] = false;
    let lost = fleet(&mut sim, false)
        .into_iter()
        .chain(fleet(&mut sim, true));
    let lost: Vec<(Entity, Vec2)> = lost.collect();
    let middle = lost.iter().map(|s| s.1).sum::<Vec2>() / lost.len() as f32;
    lost.iter().for_each(|s| assert!(sim.world.despawn(s.0)));
    let mut all = sim.world.query::<&mut Building>();
    let mut all = all.iter_mut(&mut sim.world);
    let yard = all.find(|b| b.owner == 0 && b.kind == BuildingKind::Shipyard);
    let mut yard = yard.unwrap();
    yard.stock = [60, 40, 24];
    let yard = yard.at;
    enrich(&mut sim, 600.0);
    let place = yard + (middle - yard).normalize() * 105.0;
    let sea = &sim.world.resource::<Sea>().0.map;
    let place = sea.nearest_free(place, None, 200).unwrap();
    let kind = UnitKind::find(Chassis::Submarine, "ASW").unwrap();
    let foes = put(&mut sim, kind, 1, 2, place);
    for _ in 0..36 {
        run(&mut sim, 10.0);
        if foes.iter().all(|id| at(&sim, *id).is_none()) {
            return;
        }
    }
    panic!("they are still there after six minutes");
}

/// Hardly anything on land hits a ship. A fight against some of them would never end, so it would look hopeless.
#[test]
fn ships_at_the_coast_do_not_keep_an_army_away() {
    let (home, there) = (vec2(500.0, 500.0), vec2(1200.0, 1200.0));
    let mut sim = camp(12, &[(BuildingKind::Headquarters, 0, home)]);
    let ids = put(&mut sim, UnitKind::TANK, 1, 5, there);
    run(&mut sim, 3.0);
    let find = |chassis, role| UnitKind::find(chassis, role).unwrap();
    let guards = |mind: &mut Mind, kinds: &[UnitKind]| {
        for (id, kind) in ids.iter().zip(kinds) {
            mind.senses.meet(Foe {
                id: *id,
                kind: *kind,
                owner: 1,
                at: there,
                tick: mind.senses.tick,
            });
        }
        mind.senses.guards_near(there, 500.0)
    };
    let mut army = Mix::default();
    army.add(&Punch::of_unit(UnitKind::TANK), 6.0);
    let tanks = [UnitKind::TANK; 2];
    let alone = army.against(&guards(mind(&mut sim), &tanks));
    mind(&mut sim).senses.foes.clear();
    let boat = find(Chassis::Submarine, "ASW");
    let idle = [tanks[0], tanks[1], find(Chassis::CargoShip, "Cargo"), boat];
    let with_idle = army.against(&guards(mind(&mut sim), &idle));
    assert!(
        alone > 4.0 && (with_idle - alone).abs() < 0.01,
        "{alone} {with_idle}"
    );
    mind(&mut sim).senses.foes.clear();
    let shoots = [tanks[0], tanks[1], find(Chassis::Destroyer, "Shore")];
    let shelled = army.against(&guards(mind(&mut sim), &shoots));
    assert!(shelled < alone * 0.95, "{alone} {shelled}");
}

/// Where the cargo ships of this side are.
fn own_ships(sim: &mut Sim, owner: u8) -> Vec<Vec2> {
    let mut all = sim.world.query::<(&Unit, &Pos)>();
    let all = all.iter(&sim.world);
    let ships = all.filter(|(u, _)| u.owner == owner && u.kind.sails() && u.kind.hauls());
    ships.map(|(_, p)| p.0).collect()
}

/// Three full ships once lay in the harbour for a quarter of an hour, because they had been called for the next landing.
#[test]
fn a_ship_with_people_on_board_is_not_called_for_others() {
    let mut sim = strait(4);
    run(&mut sim, 2.0);
    sim.world.resource_mut::<Rules>().machine = [false; _];
    let port = mind(&mut sim).senses.boats[0].1;
    let ship = UnitKind::find(Chassis::CargoShip, "Cargo").unwrap();
    put(&mut sim, ship, 0, 2, port);
    let idle = move |sim: &mut Sim| {
        let orders = ask(sim, move |mind, view, orders| {
            mind.look(view);
            orders.push(Command::Go {
                units: mind.idle_ships(view, port),
                goal: port,
                mode: Mode::Move,
            });
        });
        let [Command::Go { units, .. }] = &orders[..] else {
            panic!("one order")
        };
        units.clone()
    };
    let before = idle(&mut sim);
    assert!(before.len() >= 2, "{before:?}");
    // Whoever hauls goods takes nobody along.
    sim.send(Command::Go {
        units: before.clone(),
        goal: port,
        mode: Mode::Move,
    });
    let other = own_ships(&mut sim, 1)[0];
    let land = &sim.world.resource::<Nav>().map;
    let shore = |p: Vec2| land.nearest_free(p, None, 600).expect("a shore");
    let (from, goal) = (shore(port), shore(other));
    let men = put(&mut sim, UnitKind::RIFLEMAN, 0, 40, from);
    sim.send(Command::Ferry(ferry::Job::Go {
        owner: 0,
        units: men,
        goal,
    }));
    for _ in 0..90 {
        run(&mut sim, 2.0);
        let mut aboard = sim.world.query::<&transport::Passenger>();
        let ship = aboard.iter(&sim.world).next().map(|p| p.carrier);
        if let Some(ship) = ship {
            assert!(before.contains(&ship));
            assert!(!idle(&mut sim).contains(&ship));
            return;
        }
    }
    panic!("nobody has gone on board");
}

/// Without a yard nobody gets to an enemy across the sea.
#[test]
fn a_yard_that_was_lost_is_built_again() {
    let mut sim = strait(2);
    run(&mut sim, 3.0);
    let yard = |b: &Building| b.kind == BuildingKind::Shipyard && b.owner == 0;
    let mut all = sim.world.query::<(Entity, &Building)>();
    let all: Vec<_> = all.iter(&sim.world).map(|(id, b)| (id, *b)).collect();
    let lost = all.iter().find(|(_, b)| yard(b)).unwrap();
    sim.world.entity_mut(lost.0).get_mut::<Health>().unwrap().0 = 0;
    run(&mut sim, 2.0);
    enrich(&mut sim, 3000.0);
    let mut left = 0;
    for _ in 0..18 {
        run(&mut sim, 10.0);
        let mut all = sim.world.query::<&Building>();
        left = all.iter(&sim.world).filter(|b| yard(b)).count();
        if left > 0 {
            break;
        }
    }
    assert_eq!(left, 1);
}

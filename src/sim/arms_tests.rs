//! Special ammunition, defence against missiles, mines, ICBMs, stances and experience.

use super::ammo::Ammo;
use super::arms::{Act, Arms, Stance, Tasks, shells_to};
use super::buildings::BuildingKind;
use super::fight::{Fired, Gun};
use super::mines::Mines;
use super::orders::Command;
use super::rounds::{Rounds, Target};
use super::smoke::Smoke;
use super::terrain::Terrain;
use super::units::{Chassis, TICKS, UnitKind};
use super::vision::Vision;
use super::weapons::Weapon;
use super::*;
use crate::same;
use bevy::math::{vec2, vec3};

const CHUNKS: IVec2 = IVec2::splat(8);

fn start() -> Sim {
    let terrain = Terrain::from_heights(CHUNKS, |_| 20.0);
    let land = Land::new(Arc::new(terrain), Vec::new());
    let settings = Settings {
        threads: 4,
        nav_threads: 2,
        repeatable: true,
        unit_limit: 0,
    };
    Sim::new(land, CHUNKS, settings)
}

fn put(sim: &mut Sim, chassis: Chassis, role: &str, owner: u8, at: Vec2) -> Entity {
    let kind = UnitKind::find(chassis, role).unwrap_or_else(|| panic!("no {chassis:?} {role}"));
    let mut unit = base::unit(kind, owner, at, 0.0);
    if kind.def().domain == units::Domain::Air {
        unit.height = Height {
            now: 140.0,
            last: 140.0,
        };
    }
    sim.world.spawn(unit).id()
}

fn build(sim: &mut Sim, kind: BuildingKind, owner: u8, at: Vec2) {
    sim.install(|world| scenario::build(world, &[(kind, owner, at)]));
}

fn act(sim: &mut Sim, unit: Entity, act: Act) {
    sim.send(Command::Arms {
        units: vec![unit],
        act,
    });
}

fn run(sim: &mut Sim, seconds: f32) {
    (0..(seconds * TICKS) as u32).for_each(|_| sim.step());
}

/// Steps until this is so and says after how many ticks.
fn until(sim: &mut Sim, seconds: f32, mut so: impl FnMut(&Sim) -> bool) -> Option<u32> {
    (0..(seconds * TICKS) as u32).find(|_| {
        sim.step();
        so(sim)
    })
}

fn health(sim: &Sim, id: Entity) -> f32 {
    sim.world
        .get::<Health>(id)
        .map_or(0.0, |h| h.0 as f32 / HEALTH_UNIT)
}

fn place(sim: &Sim, id: Entity) -> Vec2 {
    sim.world.get::<Pos>(id).unwrap().0
}

fn flying(sim: &Sim) -> usize {
    sim.world.resource::<Rounds>().all.len()
}

/// Fires a weapon at a place without anybody who has to aim it.
fn fire(sim: &mut Sim, weapon: Weapon, ammo: Ammo, owner: u8, to: Vec2, target: Option<Target>) {
    let shot = Shot {
        from: vec3(to.x - 600.0, 150.0, to.y),
        to: vec3(to.x, 20.0, to.y),
        weapon,
        kind: None,
        slot: 0,
        by: None,
        owner,
    };
    let fired = Fired {
        shot,
        by: Entity::PLACEHOLDER,
        target,
        missile: None,
        ammo,
        rank: 0,
        carried: Vec2::ZERO,
        leads: Vec2::ZERO,
        power: 1.0,
        guided: 0.0,
    };
    sim.world.resource_scope(|world, mut rounds: Mut<Rounds>| {
        rounds.start(world.resource::<Land>(), &fired);
    });
}

#[test]
fn a_place_is_shelled_until_another_order_comes() {
    let mut sim = start();
    let gun = put(&mut sim, Chassis::Tank, "Howitzer", 0, vec2(60.0, 500.0));
    let reach = Weapon::Howitzer.def().range;
    let at = vec2(60.0 + reach + 60.0, 500.0);
    // Nobody of the gun's side sees him.
    let foe = put(&mut sim, Chassis::Truck, "Cargo", 1, at);
    let full = health(&sim, foe);
    act(&mut sim, gun, Act::Shell { at, radius: 10.0 });
    run(&mut sim, 2.0);
    assert_eq!(flying(&sim), 0, "out of reach it has to drive first");
    assert!(until(&mut sim, 60.0, |s| health(s, foe) < full).is_some());
    // It has fired its first shells on the way.
    run(&mut sim, 10.0);
    let stands = place(&sim, gun);
    assert!(stands.distance(at) <= reach && stands.x > 60.0);
    run(&mut sim, 20.0);
    assert_eq!(place(&sim, gun), stands, "it stays where it is");
    assert!(sim.world.get::<Arms>(gun).unwrap().strike.is_some());
    sim.send(Command::Stop { units: vec![gun] });
    run(&mut sim, 12.0);
    assert_eq!(flying(&sim), 0);
    assert!(sim.world.get::<Arms>(gun).unwrap().strike.is_none());
}

#[test]
fn guns_turn_to_the_place_they_shell() {
    for (chassis, role) in [
        (Chassis::Tank, "Howitzer"),
        (Chassis::HeavyInfantry, "Mortar"),
    ] {
        for way in [vec2(300.0, 100.0), vec2(0.0, -300.0), vec2(-300.0, 0.0)] {
            let mut sim = start();
            let from = vec2(500.0, 500.0);
            let gun = put(&mut sim, chassis, role, 0, from);
            let shell = Act::Shell {
                at: from + way,
                radius: 10.0,
            };
            act(&mut sim, gun, shell);
            let fired = until(&mut sim, 15.0, |s| flying(s) > 0);
            assert!(fired.is_some(), "{role} towards {way}");
        }
    }
}

#[test]
fn cluster_shells_split_and_cover_more_ground() {
    let hurt = |ammo: Ammo| {
        let mut sim = start();
        let men: Vec<Entity> = (0..24)
            .map(|i| {
                let p = vec2(500.0, 500.0) + same::from_angle(i as f32 * 2.4) * (45.0 + i as f32);
                put(&mut sim, Chassis::LightInfantry, "Rifle", 1, p)
            })
            .collect();
        let full = health(&sim, men[0]);
        fire(
            &mut sim,
            Weapon::Howitzer,
            ammo,
            0,
            vec2(500.0, 500.0),
            None,
        );
        let most = (0..100).map(|_| {
            sim.step();
            flying(&sim)
        });
        let most = most.max().unwrap();
        let hurt = men.iter().filter(|m| health(&sim, **m) < full).count();
        (most, hurt)
    };
    let (rounds, usual) = hurt(Ammo::Usual);
    assert_eq!(rounds, 1);
    let (parts, cluster) = hurt(Ammo::Cluster);
    assert_eq!(parts, 8);
    assert!(cluster > usual * 2, "{cluster} and {usual}");
}

#[test]
fn smoke_hides_and_disperses() {
    let mut sim = start();
    let tank = put(&mut sim, Chassis::Tank, "Tank gun", 0, vec2(300.0, 500.0));
    act(&mut sim, tank, Act::Stance(Stance::Hold));
    let foe = put(&mut sim, Chassis::Truck, "Cargo", 1, vec2(520.0, 500.0));
    fire(
        &mut sim,
        Weapon::Howitzer,
        Ammo::Smoke,
        0,
        vec2(420.0, 500.0),
        None,
    );
    assert!(
        until(&mut sim, 5.0, |s| !s
            .world
            .resource::<Smoke>()
            .clouds
            .is_empty())
        .is_some()
    );
    act(&mut sim, tank, Act::Stance(Stance::Free));
    run(&mut sim, 10.0);
    let full = f32::from(UnitKind::TRUCK.def().health as u16);
    assert_eq!(health(&sim, foe), full, "nobody fires through smoke");
    let vision = sim.world.resource::<Vision>();
    assert_eq!(vision.at(vec2(520.0, 500.0)) & 1, 0);
    assert_eq!(vision.at(vec2(300.0, 600.0)) & 1, 1);
    run(&mut sim, 15.0);
    assert!(health(&sim, foe) < full, "after a while it is gone");
}

#[test]
fn an_emp_stops_vehicles_and_blinds_radar_for_a_while() {
    let mut sim = start();
    let radar = put(&mut sim, Chassis::Car, "Radar", 0, vec2(400.0, 500.0));
    let truck = put(&mut sim, Chassis::Truck, "Cargo", 0, vec2(420.0, 520.0));
    let man = put(
        &mut sim,
        Chassis::LightInfantry,
        "Rifle",
        0,
        vec2(400.0, 540.0),
    );
    let foe = put(&mut sim, Chassis::Truck, "Cargo", 1, vec2(900.0, 500.0));
    let found = |sim: &Sim| sim.world.get::<Seen>(foe).unwrap().found & 1 != 0;
    run(&mut sim, 1.0);
    assert!(found(&sim));
    fire(
        &mut sim,
        Weapon::Bombs,
        Ammo::Emp,
        1,
        vec2(420.0, 500.0),
        None,
    );
    let hit = |s: &Sim| !s.world.resource::<Tasks>().stunned.is_empty();
    assert!(until(&mut sim, 10.0, hit).is_some());
    assert!(!sim.world.resource::<Tasks>().is_stunned(man));
    sim.send(Command::Go {
        units: vec![truck, man],
        goal: vec2(420.0, 700.0),
        mode: travel::Mode::Move,
    });
    run(&mut sim, 5.0);
    let stood = place(&sim, truck);
    assert!(stood.distance(vec2(420.0, 520.0)) < 1.0, "{stood}");
    assert!(place(&sim, man).y > 545.0);
    assert!(!found(&sim), "the radar is off");
    assert_eq!(health(&sim, radar), UnitKind::CAR.def().health as f32);
    run(&mut sim, 45.0);
    assert!(place(&sim, truck).distance(vec2(420.0, 700.0)) < 12.0);
    assert!(found(&sim));
}

#[test]
fn mines_are_laid_hidden_and_go_off_under_enemies() {
    let mut sim = start();
    let sapper = put(
        &mut sim,
        Chassis::HeavyInfantry,
        "Mines",
        0,
        vec2(400.0, 480.0),
    );
    act(
        &mut sim,
        sapper,
        Act::LayMines {
            from: vec2(420.0, 440.0),
            to: vec2(420.0, 560.0),
        },
    );
    let mines = |sim: &Sim| sim.world.resource::<Mines>().all.len();
    assert!(until(&mut sim, 90.0, |s| mines(s) == 5).is_some());
    assert!(
        sim.world
            .resource::<Mines>()
            .all
            .iter()
            .all(|m| m.known == 1)
    );
    // His own people walk over them.
    run(&mut sim, 3.0);
    sim.send(Command::Go {
        units: vec![sapper],
        goal: vec2(300.0, 100.0),
        mode: travel::Mode::Move,
    });
    run(&mut sim, 30.0);
    assert_eq!(mines(&sim), 5);
    let car = put(&mut sim, Chassis::Truck, "Cargo", 1, vec2(500.0, 500.0));
    let full = health(&sim, car);
    sim.send(Command::Go {
        units: vec![car],
        goal: vec2(340.0, 500.0),
        mode: travel::Mode::Move,
    });
    assert!(until(&mut sim, 25.0, |s| mines(s) < 5).is_some());
    assert!(health(&sim, car) < full);
    // Whoever knows mines finds those that are left.
    let other = put(
        &mut sim,
        Chassis::HeavyInfantry,
        "Mines",
        1,
        vec2(520.0, 440.0),
    );
    act(&mut sim, other, Act::ClearMines(vec2(430.0, 500.0)));
    assert!(until(&mut sim, 120.0, |s| mines(s) == 0).is_some());
    assert!(health(&sim, other) > 0.0);
}

#[test]
fn research_makes_mines_stronger_and_peace_disarms_them() {
    use super::nation::{Job, advance, perks::Perk, relations::Pact};
    // Lays one mine, sends a tank across and returns the damage.
    let hurt = |perks: &[Perk], peace: bool| {
        let mut sim = start();
        advance(&mut sim, 0, perks);
        let kind = "Mines";
        let sapper = put(
            &mut sim,
            Chassis::HeavyInfantry,
            kind,
            0,
            vec2(410.0, 500.0),
        );
        let (from, to) = (vec2(420.0, 500.0), vec2(421.0, 500.0));
        act(&mut sim, sapper, Act::LayMines { from, to });
        let mines = |sim: &Sim| sim.world.resource::<Mines>().all.len();
        assert!(until(&mut sim, 30.0, |s| mines(s) == 1).is_some());
        sim.world.despawn(sapper);
        if peace {
            for (owner, to) in [(0, 1), (1, 0)] {
                let pact = Pact::Alliance;
                sim.send(Command::Nation(Job::Offer { owner, to, pact }));
                sim.step();
            }
        }
        let car = put(&mut sim, Chassis::Tank, "Tank gun", 1, vec2(480.0, 500.0));
        let full = health(&sim, car);
        sim.send(Command::Go {
            units: vec![car],
            goal: vec2(340.0, 500.0),
            mode: travel::Mode::Move,
        });
        run(&mut sim, 20.0);
        assert_eq!(mines(&sim), usize::from(peace));
        full - health(&sim, car)
    };
    let usual = hurt(&[], false);
    let shock_and_awe = Perk(54);
    let better = hurt(&[shock_and_awe], false);
    assert!(usual > 0.0 && better > usual * 1.05, "{usual} {better}");
    assert_eq!(hurt(&[], true), 0.0);
}

#[test]
fn an_icbm_flies_far_and_leaves_a_crater() {
    let mut sim = start();
    put(&mut sim, Chassis::Car, "ICBM", 0, vec2(60.0, 60.0));
    let at = vec2(800.0, 800.0);
    build(&mut sim, BuildingKind::Storage, 1, at);
    let tank = put(&mut sim, Chassis::Tank, "Tank gun", 1, vec2(800.0, 860.0));
    run(&mut sim, 0.2);
    let ready = |sim: &Sim| {
        sim.world.resource::<Tasks>().ready[0].load(std::sync::atomic::Ordering::Relaxed)
    };
    assert_eq!(ready(&sim), 1);
    sim.send(Command::Launch { owner: 0, at });
    sim.send(Command::Launch { owner: 0, at });
    run(&mut sim, 0.2);
    assert_eq!((flying(&sim), ready(&sim)), (1, 0), "it has only one");
    let ticks = until(&mut sim, 60.0, |s| flying(s) == 0).unwrap();
    assert!(ticks > 200, "it takes a while: {ticks}");
    run(&mut sim, 0.5);
    assert_eq!(health(&sim, tank), 0.0);
    let left = sim.world.query::<&Building>().iter(&sim.world).count();
    assert_eq!(left, 0);
    let terrain = &sim.world.resource::<Land>().terrain;
    assert!(terrain.height(at) < 7.0);
    assert_eq!(terrain.height(at + vec2(120.0, 0.0)), 20.0);
}

#[test]
fn missiles_are_shot_down() {
    // Of ten missiles without anybody to stop them all hit.
    let large = Weapon::Cruise;
    let hits = |weapon: Weapon, guards: &[(BuildingKind, Vec2)]| {
        let mut sim = start();
        for (kind, at) in guards {
            build(&mut sim, *kind, 1, *at);
        }
        let truck = put(&mut sim, Chassis::Truck, "Cargo", 1, vec2(700.0, 500.0));
        sim.world.get_mut::<Health>(truck).unwrap().0 = 1_000_000;
        for _ in 0..10 {
            let target = Some(Target::Unit(truck));
            let at = vec2(700.0, 500.0);
            fire(&mut sim, weapon, Ammo::Usual, 0, at, target);
            run(&mut sim, 6.0);
        }
        let damage = 1_000_000.0 / HEALTH_UNIT - health(&sim, truck);
        damage / weapon.def().damage
    };
    let all = hits(large, &[]);
    assert!(all > 5.0, "{all}");
    let site = [(BuildingKind::AntiAir, vec2(720.0, 540.0))];
    let sam = hits(large, &site);
    assert!(sam < all * 0.6, "{sam} of {all}");
    let guns =
        [-40.0, -20.0, 20.0, 40.0].map(|y| (BuildingKind::SentryGun, vec2(690.0, 500.0 + y)));
    let gun = hits(large, &guns);
    assert!(gun < all, "{gun} of {all}");
    // What infantry fires at tanks is too small and too fast for all of them.
    let small = hits(Weapon::AntiTank, &site);
    assert_eq!(small, hits(Weapon::AntiTank, &[]));
}

#[test]
fn an_icbm_can_be_caught() {
    let caught = (0..12)
        .filter(|n| {
            let mut sim = start();
            (0..*n * 7).for_each(|_| sim.step());
            build(&mut sim, BuildingKind::AntiAir, 1, vec2(500.0, 500.0));
            let at = vec2(600.0, 600.0);
            fire(&mut sim, Weapon::Icbm, Ammo::Usual, 0, at, None);
            until(&mut sim, 60.0, |s| flying(s) == 0).unwrap();
            sim.world.resource::<Land>().terrain.height(at) > 19.0
        })
        .count();
    assert!((1..12).contains(&caught), "{caught} of 12");
}

#[test]
fn tanks_and_fighting_vehicles_protect_themselves() {
    let shot = |chassis: Chassis, role: &str| {
        let mut sim = start();
        let at = vec2(600.0, 500.0);
        let prey = put(&mut sim, chassis, role, 1, at);
        let full = health(&sim, prey);
        let (mut left, mut clouds) = (Vec::new(), 0);
        for _ in 0..2 {
            let target = Some(Target::Unit(prey));
            fire(&mut sim, Weapon::AntiTank, Ammo::Usual, 0, at, target);
            run(&mut sim, 6.0);
            left.push(health(&sim, prey) / full);
            clouds = clouds.max(sim.world.resource::<Smoke>().clouds.len());
        }
        (left, clouds)
    };
    let (left, _) = shot(Chassis::Tank, "Tank gun");
    assert_eq!(left[0], 1.0, "the first one is stopped");
    assert!(left[1] < 1.0, "the second comes too soon");
    let (left, clouds) = shot(Chassis::Ifv, "AT");
    assert_eq!((left[0], clouds), (1.0, 1), "it hides in smoke");
    let (left, _) = shot(Chassis::Truck, "Cargo");
    assert!(left[0] < 1.0);
}

#[test]
fn flares_lead_missiles_astray() {
    let mut sim = start();
    let ship = put(&mut sim, Chassis::Vtol, "Multi", 1, vec2(500.0, 500.0));
    sim.world.get_mut::<Health>(ship).unwrap().0 = 1_000_000;
    let mut flares = 0;
    let shots = 40;
    let before = health(&sim, ship);
    for _ in 0..shots {
        let target = Some(Target::Unit(ship));
        let at = place(&sim, ship);
        fire(&mut sim, Weapon::Manpads, Ammo::Usual, 0, at, target);
        for _ in 0..60 {
            sim.step();
            flares += sim.world.resource::<Events>().flares.len();
        }
    }
    let hits = (before - health(&sim, ship)) / Weapon::Manpads.def().damage;
    assert!(flares >= 8, "{flares}");
    // There is a flare for about 16 of them, and 6 of 10 missiles follow it: 30 hits, give or take a few.
    assert!(hits > 5.0 && hits < 37.0, "{hits} of {shots}");
}

/// Buildings are looked up in cells of 256 m; this one has its middle in another cell than the shell.
#[test]
fn a_shell_near_the_wall_hurts_a_building_of_the_next_cell() {
    let mut sim = start();
    build(&mut sim, BuildingKind::ChipFactory, 1, vec2(516.0, 640.0));
    let mut all = sim.world.query::<(Entity, &Building)>();
    let (id, wall) = {
        let (id, b) = all.iter(&sim.world).next().unwrap();
        assert!(b.at.x > 512.0, "{}", b.at);
        (id, b.at.x - b.frame().half.x)
    };
    let edge = wall - 10.0 + Weapon::Mortar.def().blast();
    assert!(edge < 511.0, "the blast reaches the next cell: {edge}");
    run(&mut sim, 1.0);
    let before = health(&sim, id);
    fire(
        &mut sim,
        Weapon::Mortar,
        Ammo::Usual,
        0,
        vec2(wall - 10.0, 640.0),
        None,
    );
    run(&mut sim, 12.0);
    assert_eq!(flying(&sim), 0);
    assert!(health(&sim, id) < before);
}

#[test]
fn stances_decide_who_begins() {
    let duel = |stance: Stance, enemy: &str, x: f32| {
        let mut sim = start();
        let at = vec2(500.0, 500.0);
        let mine = put(&mut sim, Chassis::HeavyInfantry, "MG", 0, at);
        act(&mut sim, mine, Act::Stance(stance));
        run(&mut sim, 3.0);
        let kind = if enemy == "Worker" {
            Chassis::Worker
        } else {
            Chassis::LightInfantry
        };
        let foe = put(&mut sim, kind, enemy, 1, at + vec2(x, 0.0));
        let full = health(&sim, foe);
        run(&mut sim, 6.0);
        (health(&sim, foe) < full, sim)
    };
    assert!(duel(Stance::Free, "Worker", 120.0).0);
    assert!(!duel(Stance::Hold, "Worker", 120.0).0);
    assert!(!duel(Stance::Hold, "Rifle", 60.0).0);
    assert!(!duel(Stance::Return, "Worker", 60.0).0);
    assert!(duel(Stance::Return, "Rifle", 60.0).0);
    // From an ambush only what comes close is attacked.
    assert!(!duel(Stance::Ambush, "Worker", 120.0).0);
    assert!(duel(Stance::Ambush, "Worker", 60.0).0);
}

#[test]
fn who_lies_in_ambush_is_not_seen() {
    let mut sim = start();
    let man = put(
        &mut sim,
        Chassis::LightInfantry,
        "Rifle",
        0,
        vec2(500.0, 500.0),
    );
    put(&mut sim, Chassis::Worker, "Worker", 1, vec2(500.0, 590.0));
    let seen = |sim: &Sim| sim.world.get::<Seen>(man).unwrap().eyes & 2 != 0;
    run(&mut sim, 1.0);
    assert!(seen(&sim));
    act(&mut sim, man, Act::Stance(Stance::Ambush));
    run(&mut sim, 3.0);
    assert!(!seen(&sim), "90 m away nobody finds him");
    put(&mut sim, Chassis::Worker, "Worker", 1, vec2(500.0, 470.0));
    run(&mut sim, 0.5);
    assert!(seen(&sim), "30 m away they do");
}

#[test]
fn kills_teach() {
    let mut sim = start();
    let tank = put(&mut sim, Chassis::Tank, "Tank gun", 0, vec2(500.0, 500.0));
    let before = health(&sim, tank);
    for i in 0..4 {
        put(
            &mut sim,
            Chassis::Truck,
            "Cargo",
            1,
            vec2(620.0, 440.0 + i as f32 * 40.0),
        );
    }
    let rank = |sim: &Sim| sim.world.get::<Arms>(tank).unwrap().rank();
    assert_eq!(rank(&sim), 0);
    assert!(until(&mut sim, 90.0, |s| rank(s) > 0).is_some());
    assert!((health(&sim, tank) - before * 1.1).abs() < 1.0);
}

#[test]
fn ammunition_is_loaded_where_it_fits() {
    let mut sim = start();
    let tank = put(&mut sim, Chassis::Tank, "Tank gun", 0, vec2(500.0, 500.0));
    act(&mut sim, tank, Act::Load(Ammo::Cluster));
    run(&mut sim, 0.1);
    let gun = |sim: &Sim| *sim.world.get::<Gun>(tank).unwrap();
    assert_eq!(gun(&sim).ammo[0], Ammo::Usual);
    act(&mut sim, tank, Act::Load(Ammo::HighExplosive));
    run(&mut sim, 0.1);
    assert_eq!(gun(&sim).ammo[0], Ammo::HighExplosive);
    assert!(gun(&sim).reload[0] > 0, "it takes as long as after a shot");
}

#[test]
fn a_battle_with_everything_is_the_same_for_any_number_of_threads() {
    let fight = |threads: usize| {
        let mut sim = Scenario::Arms.start(Settings {
            threads,
            nav_threads: 2,
            repeatable: true,
            unit_limit: 0,
        });
        run(&mut sim, 20.0);
        let mut units = sim.world.query::<(Entity, &Pos, &Health)>();
        let units: Vec<(Entity, [u32; 2], i32)> = units
            .iter(&sim.world)
            .map(|(id, p, h)| (id, p.0.to_array().map(f32::to_bits), h.0))
            .collect();
        (units, sim.world.resource::<Mines>().all.len())
    };
    let one = fight(1);
    assert!(!one.0.is_empty());
    assert!(one == fight(6));
}

#[test]
fn experience_and_stance_survive_a_ride() {
    let mut sim = start();
    let truck = put(&mut sim, Chassis::Truck, "Cargo", 0, vec2(500.0, 500.0));
    let man = put(
        &mut sim,
        Chassis::LightInfantry,
        "Rifle",
        0,
        vec2(515.0, 500.0),
    );
    sim.world.get_mut::<Arms>(man).unwrap().skill = 35;
    act(&mut sim, man, Act::Stance(Stance::Hold));
    sim.send(Command::Board {
        units: vec![man],
        carrier: truck,
    });
    until(&mut sim, 20.0, |s| s.world.get::<Pos>(man).is_none()).expect("he gets in");
    sim.send(Command::Unload {
        units: vec![truck],
        at: vec2(560.0, 500.0),
    });
    until(&mut sim, 20.0, |s| s.world.get::<Pos>(man).is_some()).expect("he gets out");
    let arms = sim.world.get::<Arms>(man).unwrap();
    assert_eq!((arms.rank(), arms.stance), (2, Stance::Hold));
    assert!(sim.world.get::<Gun>(man).unwrap().hold);
}

#[test]
fn a_bomber_launches_only_from_the_air() {
    let mut sim = start();
    let mut all = UnitKind::all();
    let kind = all
        .find(|k| k.flies() && k.def().has(Weapon::Icbm))
        .expect("a bomber with an ICBM");
    let bomber = sim
        .world
        .spawn(base::unit(kind, 0, vec2(300.0, 300.0), 0.0))
        .id();
    let at = vec2(700.0, 700.0);
    let launch = |sim: &mut Sim| {
        sim.send(Command::Launch { owner: 0, at });
        run(sim, 0.2);
        let rounds = sim.world.resource::<Rounds>();
        rounds
            .all
            .iter()
            .filter(|r| r.weapon == Weapon::Icbm)
            .count()
    };
    let slot = kind.def().armed().position(|w| w == Weapon::Icbm).unwrap();
    let left = |sim: &Sim| sim.world.get::<Gun>(bomber).unwrap().rounds[slot];
    assert_eq!(launch(&mut sim), 0);
    assert_eq!(left(&sim), 1);
    let up = |sim: &mut Sim| {
        *sim.world.get_mut::<Height>(bomber).unwrap() = Height {
            now: 140.0,
            last: 140.0,
        };
    };
    up(&mut sim);
    assert_eq!(launch(&mut sim), 1);
    assert_eq!(left(&sim), 0);
    // It had only this one.
    up(&mut sim);
    assert_eq!(launch(&mut sim), 1);
}

#[test]
fn helicopters_drop_what_they_are_loaded_with() {
    let mut sim = start();
    let mut all = UnitKind::all();
    let kind = all
        .find(|k| k.flies() && k.def().hovers() && k.def().has(Weapon::Bombs))
        .expect("a helicopter with bombs");
    let mut unit = base::unit(kind, 0, vec2(400.0, 500.0), 0.0);
    unit.height = Height {
        now: 140.0,
        last: 140.0,
    };
    let flyer = sim.world.spawn(unit).id();
    let rounds = |sim: &Sim| sim.world.get::<Gun>(flyer).unwrap().rounds[0];
    let all = rounds(&sim);
    let tank = put(&mut sim, Chassis::Tank, "Tank gun", 1, vec2(560.0, 500.0));
    let whole = health(&sim, tank);
    act(&mut sim, flyer, Act::Load(Ammo::Emp));
    sim.send(Command::Attack {
        units: vec![flyer],
        target: Target::Unit(tank),
    });
    let stunned = |s: &Sim| s.world.resource::<Tasks>().is_stunned(tank);
    until(&mut sim, 60.0, stunned).expect("the bomb switches it off");
    assert_eq!(health(&sim, tank), whole);
    assert!(rounds(&sim) < all);
}

#[test]
fn a_ship_sails_to_where_it_can_shell_from() {
    // Land in the west, the sea everywhere else.
    let chunks = IVec2::splat(16);
    let terrain = Terrain::from_heights(chunks, |p| if p.x < 300.0 { 5.0 } else { -15.0 });
    let land = Land::new(Arc::new(terrain), Vec::new());
    let settings = Settings {
        threads: 4,
        nav_threads: 2,
        repeatable: true,
        unit_limit: 0,
    };
    let mut sim = Sim::new(land, chunks, settings);
    let mut all = UnitKind::all();
    let kind = all
        .find(|k| k.sails() && shells_to(*k, false).is_some_and(|r| r < 5000.0))
        .expect("a ship with a howitzer");
    let ship = sim
        .world
        .spawn(base::unit(kind, 0, vec2(1900.0, 500.0), 0.0))
        .id();
    let at = vec2(150.0, 500.0);
    act(&mut sim, ship, Act::Shell { at, radius: 0.0 });
    let fired = until(&mut sim, 90.0, |s| flying(s) > 0);
    assert!(fired.is_some());
    // It stays an order until there is another one.
    assert!(sim.world.get::<Arms>(ship).unwrap().strike.is_some());
}

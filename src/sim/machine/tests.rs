//! Tests of the machine.

use super::super::base::{self, Rules};
use super::super::buildings::BuildingKind;
use super::super::maps;
use super::super::outcome::{Character, Level, Seat, Setup};
use super::super::scenario::build;
use super::super::terrain::Terrain;
use super::super::units::{Chassis, TICKS, UnitKind};
use super::super::*;
use super::Machine;
use super::senses::Mark;
use bevy::math::vec2;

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

/// Two islands with the sea between them, the second one without anybody who thinks.
#[test]
fn an_army_goes_over_the_sea() {
    const CHUNKS: IVec2 = IVec2::splat(12);
    let (home, there) = (vec2(250.0, 768.0), vec2(1280.0, 768.0));
    let terrain = Terrain::from_heights(CHUNKS, |p| {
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
    let mut sim = Sim::new(land, CHUNKS, settings);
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
    for i in 0..12 {
        let at = home + vec2((i % 4) as f32 * 14.0 - 90.0, (i / 4) as f32 * 14.0 + 40.0);
        sim.world.spawn(base::unit(UnitKind::TANK, 0, at, 0.0));
    }
    sim.world.resource_mut::<Rules>().machine[0] = true;
    run(&mut sim, 2.0);
    // It has been there before.
    let mut all = sim.world.query::<(Entity, &Building)>();
    let (id, b) = all.iter(&sim.world).find(|(_, b)| b.owner == 1).unwrap();
    let mark = Mark {
        id,
        kind: b.kind,
        owner: 1,
        at: b.at,
    };
    let mut machine = sim.world.resource_mut::<Machine>();
    let mind = machine.minds[0].as_mut().unwrap();
    mind.senses.marks.push(mark);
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

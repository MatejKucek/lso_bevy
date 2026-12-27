//! What `lso_bevy shot` shows of launch pads and satellites: "pad", "liftoff", "release", "foe", "laser" and "space".

use bevy::math::vec2;
use bevy::prelude::*;
use lso_bevy::game::camera::Rig;
use lso_bevy::game::orbital::Space;
use lso_bevy::game::{Battle, PLAYER};
use lso_bevy::sim::buildings::BuildingKind;
use lso_bevy::sim::nation::{advance, perks::Perk};
use lso_bevy::sim::orbital::{Job, Orbit, PASS, Payload, Phase, SatKind, Task};
use lso_bevy::sim::runner::Runner;
use lso_bevy::sim::scenario::{self, BASES};
use lso_bevy::sim::{Building, Command, Scenario, Sim};

/// From the middle of the own base.
pub const PADS: [Vec2; 2] = [vec2(-120.0, 200.0), vec2(-60.0, 235.0)];

pub fn view(view: &str) -> Option<(Scenario, Rig)> {
    let start = match view {
        "pad" => Rig::new(BASES[0] + PADS[0].lerp(PADS[1], 0.5), 210.0, -20.0, 16.0),
        "liftoff" => Rig::new(BASES[0] + PADS[1], 480.0, -20.0, 27.0),
        "release" => Rig::new(BASES[0] + PADS[1], 900.0, 160.0, 46.0),
        // An enemy's rocket, where one sees nothing.
        "foe" => Rig::new(BASES[1] - PADS[1], 900.0, 20.0, 46.0),
        "laser" => Rig::new(BASES[1], 420.0, 20.0, 34.0),
        "space" => Rig::new(Vec2::splat(2048.0), 4300.0, 0.0, 62.0),
        _ => return None,
    };
    Some((Scenario::Skirmish, start))
}

/// A finished launch pad with the goods for a satellite.
pub fn pad(sim: &mut Sim, owner: u8, at: Vec2, payload: Payload) -> Entity {
    let list = [(BuildingKind::LaunchPad, owner, at)];
    sim.install(|world| scenario::build(world, &list));
    let mut all = sim.world.query::<(Entity, &mut Building)>();
    let mut all = all.iter_mut(&mut sim.world);
    let (id, mut pad) = all.find(|b| b.1.at.distance(at) < 2.0).expect("a pad");
    pad.stock = payload.price().goods;
    id
}

pub fn prepare(sim: &mut Sim, view: &str) {
    if self::view(view).is_none() {
        return;
    }
    if view == "foe" {
        advance(sim, 1, &[Perk::ORBITAL_PROGRAM]);
        let load = Payload::Sat(SatKind::Laser);
        let pad = pad(sim, 1, BASES[1] - PADS[1], load);
        sim.world.resource_mut::<Orbit>().load(pad, 1, load);
        return;
    }
    advance(sim, PLAYER, &[Perk::ORBITAL_PROGRAM]);
    let loads = [SatKind::Recon, SatKind::Laser].map(Payload::Sat);
    let pads = [0, 1].map(|i| pad(sim, PLAYER, BASES[0] + PADS[i], loads[i]));
    let mut orbit = sim.world.resource_mut::<Orbit>();
    for (pad, payload) in pads.into_iter().zip(loads) {
        orbit.load(pad, PLAYER, payload);
    }
    if matches!(view, "pad" | "liftoff" | "release") {
        return;
    }
    let foe = BASES[1];
    // Kind, owner, line and how much of the pass has gone by.
    let list = [
        (
            SatKind::Recon,
            0,
            [vec2(0.0, 900.0), vec2(4096.0, 2600.0)],
            0.35,
        ),
        (
            SatKind::Laser,
            0,
            [foe - vec2(700.0, 900.0), foe + vec2(300.0, 400.0)],
            0.6,
        ),
        (
            SatKind::Platform,
            0,
            [vec2(900.0, 0.0), vec2(1500.0, 4096.0)],
            0.7,
        ),
        (
            SatKind::Hunter,
            0,
            [vec2(0.0, 3700.0), vec2(4096.0, 3500.0)],
            0.6,
        ),
        (
            SatKind::Recon,
            1,
            [vec2(4096.0, 1700.0), vec2(0.0, 2500.0)],
            0.3,
        ),
        (
            SatKind::Platform,
            1,
            [vec2(3800.0, 4096.0), vec2(3000.0, 0.0)],
            0.15,
        ),
    ];
    for (kind, owner, line, share) in list {
        orbit.deploy(kind, owner, line);
        let sat = orbit.sats.last_mut().unwrap();
        sat.phase = Phase::Pass((PASS as f32 * share) as u32);
        match (kind, owner) {
            // It burns longer than it could, so that it is in the picture.
            (SatKind::Laser, _) => sat.beam = Some((foe + vec2(30.0, 20.0), 1200)),
            (SatKind::Platform, 0) => {
                sat.reload = 200;
                sat.ammo = 5;
                sat.task = Some(Task::Strike(vec2(2300.0, 1500.0)));
            }
            _ => {}
        }
    }
}

pub fn add(app: &mut App, view: &str) {
    match view {
        "space" => app.add_systems(Update, open),
        "pad" | "liftoff" | "release" | "foe" => app.add_systems(Update, launch),
        _ => app,
    };
}

fn open(battle: Res<Battle>, mut space: ResMut<Space>) {
    space.open = true;
    let mut own = battle.snapshot.orbit.sats.iter();
    space.chosen = own.find(|s| s.kind == SatKind::Hunter).map(|s| s.id);
}

/// One of the rockets starts, and the seconds until the picture are counted from then on.
fn launch(
    mut shot: ResMut<crate::Shot>,
    runner: Res<Runner>,
    battle: Res<Battle>,
    mut sent: Local<bool>,
) {
    let mut pads = battle.snapshot.orbit.pads.iter();
    let Some(pad) = pads.find(|p| p.payload == Payload::Sat(SatKind::Laser)) else {
        return;
    };
    if shot.since > 2.0 && !std::mem::replace(&mut *sent, true) {
        (shot.since, shot.passed) = (0.0, 0);
        shot.frames.clear();
        let own = pad.owner as usize;
        runner.send(Command::Orbital(Job::Launch {
            owner: pad.owner,
            pad: pad.id,
            from: BASES[own],
            to: BASES[1 - own],
        }));
    }
}

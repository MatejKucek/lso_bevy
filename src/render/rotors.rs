//! Turning rotors of helicopters and drones (`VtolRotors.g.cs`). A turn is baked into frames like the steps of a
//! soldier, so that it costs nothing while drawing.

use super::models::{self, Model};
use bevy::math::{Quat, Vec3, vec3};
use std::f32::consts::TAU;

pub const FRAMES: u32 = 24;
/// Seconds of a turn.
pub const TURN: f32 = 0.2;

/// Middle and axis of a rotor; which vertices belong to it is written in the model.
type Rotor = (Vec3, Vec3);

const DRONE: Vec3 = vec3(1.0282, 0.0, 1.0594);
const HELICOPTER: [Rotor; 2] = [
    (vec3(0.5, 0.0, 0.0), Vec3::Y),
    (vec3(-9.65, 3.95, 0.0), Vec3::NEG_Z),
];
const TRANSPORT: [Rotor; 2] = [
    (vec3(6.2068, 0.0, -0.0094), Vec3::Y),
    (vec3(-6.1766, 0.0, -0.0094), Vec3::NEG_Y),
];
const QUAD: [Rotor; 4] = [
    (vec3(DRONE.x, 0.0, -DRONE.z), Vec3::Y),
    (vec3(DRONE.x, 0.0, DRONE.z), Vec3::NEG_Y),
    (vec3(-DRONE.x, 0.0, DRONE.z), Vec3::Y),
    (vec3(-DRONE.x, 0.0, -DRONE.z), Vec3::NEG_Y),
];

/// Rotors of a model, or of one of its coarser levels.
pub fn of(model: &str) -> &'static [Rotor] {
    match model.split("_lod").next().unwrap_or(model) {
        "AttackHelicopter" => &HELICOPTER,
        "TransportHelicopter" => &TRANSPORT,
        "QuadDrone" => &QUAD,
        _ => &[],
    }
}

pub fn load(name: &str) -> Model {
    let mut model = Model::load(name);
    // The alpha of a colour is an eighth for the first rotor, two for the second.
    let number = models::alphas(name);
    let still = std::mem::take(&mut model.frames[0]);
    model.frames = (0..FRAMES)
        .map(|i| {
            let turns = of(name).iter().map(|(middle, axis)| {
                let turn = Quat::from_axis_angle(*axis, i as f32 / FRAMES as f32 * TAU);
                (*middle, turn)
            });
            let turns: Vec<_> = turns.collect();
            let vertex = |(&(at, normal), alpha): (&(Vec3, Vec3), &f32)| {
                let rotor = (alpha * 8.0).round() as usize;
                match turns.get(rotor.wrapping_sub(1)) {
                    Some((middle, turn)) => (*middle + *turn * (at - *middle), *turn * normal),
                    None => (at, normal),
                }
            };
            still.iter().zip(&number).map(vertex).collect()
        })
        .collect();
    model
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_blades_turn() {
        for name in ["AttackHelicopter", "TransportHelicopter", "QuadDrone"] {
            let model = load(name);
            let moved = |v: &usize| {
                let (a, b) = (model.frames[0][*v].0, model.frames[3][*v].0);
                a.distance(b) > 0.05
            };
            let count = (0..model.paint.len()).filter(moved).count();
            let share = count as f32 / model.paint.len() as f32;
            assert!((0.02..0.9).contains(&share), "{name}: {share}");
        }
    }
}

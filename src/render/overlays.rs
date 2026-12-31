//! What can be laid over the picture: how far the selection and own radars reach, where enemy weapons do, who
//! carries what where, and the front (`RangeRingRenderSystem.cs`, `SensorCoverageRenderSystem.cs`,
//! `ThreatRangeIntelRenderSystem.cs`, `StrategicOverlay*.cs`).

use super::contour::{Field, thinned};
use crate::game::camera::ON_LAND;
use crate::game::overlays::{Layer, Layers};
use crate::game::select::Selection;
use crate::game::{Battle, PLAYER};
use crate::sim::runner::{SEEN, Snapshot, UnitView};
use crate::sim::terrain::Terrain;
use crate::sim::units::AWACS_RADAR;
use crate::sim::weapons::{Weapon, layer};
use crate::sim::works::territory::{CELL, NOBODY};
use bevy::math::{IVec2, Vec3Swizzles, ivec2};
use bevy::prelude::*;

/// Lines of these overlays have a width of their own.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct Reach;

/// The front is drawn thicker.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct Front;

/// Ways of goods are seen through buildings.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct Ways;

const GUNS: Color = Color::linear_rgb(2.2, 0.55, 0.10);
const FLAK: Color = Color::linear_rgb(0.25, 1.3, 2.2);
const RADAR: Color = Color::linear_rgb(0.10, 1.6, 0.55);
const SONAR: Color = Color::linear_rgb(0.20, 0.55, 2.4);
const SIGHT: Color = Color::linear_rgb(0.75, 0.75, 0.60);
const DANGER: Color = Color::linear_rgb(2.6, 0.12, 0.10);
const DANGER_ABOVE: Color = Color::linear_rgb(2.0, 0.25, 1.6);
const FRONT: Color = Color::linear_rgb(2.6, 1.1, 0.15);

/// Lines of one overlay, made a few times a second and drawn in every frame.
#[derive(Default)]
struct Sheet {
    lines: Vec<(Vec3, Vec3, Color)>,
    since: f32,
}

#[derive(Resource, Default)]
pub struct Sheets([Sheet; Layer::ALL.len()]);

type Circles = Vec<(Vec2, f32)>;

fn outline(
    mut circles: Circles,
    terrain: &Terrain,
    color: Color,
    lines: &mut Vec<(Vec3, Vec3, Color)>,
) {
    thinned(&mut circles);
    let Some(field) = Field::of_circles(&circles) else {
        return;
    };
    let side = terrain.size();
    field.trace(|a, b| {
        if a.cmpge(Vec2::ZERO).all() && a.cmplt(side).all() {
            lines.push((lifted(terrain, a), lifted(terrain, b), color));
        }
    });
}

fn lifted(terrain: &Terrain, p: Vec2) -> Vec3 {
    p.extend(terrain.top(p) + 1.2).xzy()
}

/// How far this one's radar and sonar find something; an aircraft on the ground keeps its radar off.
fn sensors(unit: &UnitView) -> (f32, f32) {
    let def = unit.unit.kind.def();
    if !unit.unit.kind.flies() {
        return (def.radar, def.sonar);
    }
    let height = unit.height.now;
    match height < 2.0 {
        true => (0.0, 0.0),
        false if def.radar == AWACS_RADAR => ((def.radar + 5.0 * height).min(5000.0), def.sonar),
        false => (def.radar, def.sonar),
    }
}

/// Circles of a weapon against what is on the ground or water, and against what flies.
fn arms(weapon: Weapon, at: Vec2, low: &mut Circles, high: &mut Circles) {
    let def = weapon.def();
    if weapon == Weapon::None || def.range <= 0.0 {
        return;
    }
    if def.hits & !layer::AIR != 0 {
        low.push((at, def.range));
    }
    if def.hits & layer::AIR != 0 {
        high.push((at, def.range));
    }
}

/// Makes the lines of what is switched on.
pub fn survey(
    time: Res<Time<Real>>,
    battle: Res<Battle>,
    layers: Res<Layers>,
    selection: Res<Selection>,
    mut sheets: ResMut<Sheets>,
) {
    let (state, terrain) = (&battle.snapshot, &*battle.terrain);
    for (sheet, layer) in sheets.0.iter_mut().zip(Layer::ALL) {
        if !layers.has(layer) {
            if !sheet.lines.is_empty() {
                sheet.lines.clear();
            }
            sheet.since = f32::MAX;
            continue;
        }
        sheet.since += time.delta_secs();
        // Rings of the selection follow it, unless it is an army.
        let every = match layer {
            Layer::Ranges if selection.units.len() < 60 => 0.0,
            Layer::Ranges => 0.1,
            Layer::Front => 1.0,
            _ => 0.25,
        };
        if sheet.since < every {
            continue;
        }
        sheet.since = 0.0;
        sheet.lines.clear();
        let lines = &mut sheet.lines;
        match layer {
            Layer::Ranges => ranges(&battle, &selection, lines),
            Layer::Sensors => {
                let friends = state.relations.friends[PLAYER as usize];
                let (mut radar, mut sonar) = (Vec::new(), Vec::new());
                let mut add = |at: Vec2, reach: (f32, f32)| {
                    if reach.0 > 0.0 {
                        radar.push((at, reach.0));
                    }
                    if reach.1 > 0.0 {
                        sonar.push((at, reach.1));
                    }
                };
                let own = |owner: u8| friends >> owner & 1 != 0;
                for unit in state.units.iter().filter(|u| own(u.unit.owner)) {
                    add(unit.at, sensors(unit));
                }
                for (_, b, _) in state
                    .buildings
                    .iter()
                    .filter(|b| own(b.1.owner) && b.1.done)
                {
                    add(b.at, (b.kind.def().radar, b.kind.def().sonar));
                }
                outline(radar, terrain, RADAR, lines);
                outline(sonar, terrain, SONAR, lines);
                seen_edge(state, terrain, lines);
            }
            Layer::Danger => {
                let enemies = state.relations.enemies(PLAYER);
                let friends = state.relations.friends[PLAYER as usize];
                let (mut low, mut high) = (Vec::new(), Vec::new());
                let hostile = |owner: u8| enemies >> owner & 1 != 0;
                for unit in state.units.iter().filter(|u| hostile(u.unit.owner)) {
                    // Radar tells where something is, not what it is.
                    if unit.seen {
                        for weapon in unit.unit.kind.def().armed() {
                            arms(weapon, unit.at, &mut low, &mut high);
                        }
                    }
                }
                for (_, b, _) in &state.buildings {
                    if hostile(b.owner) && b.done && b.noticed & friends != 0 {
                        arms(b.kind.def().weapon, b.at, &mut low, &mut high);
                    }
                }
                outline(low, terrain, DANGER, lines);
                outline(high, terrain, DANGER_ABOVE, lines);
            }
            // These are colours, not lines (`heat`).
            Layer::Supply | Layer::Oil | Layer::Ore => {}
            Layer::Front => front(state, terrain, lines),
        }
    }
}

fn ranges(battle: &Battle, selection: &Selection, lines: &mut Vec<(Vec3, Vec3, Color)>) {
    let (state, terrain) = (&battle.snapshot, &*battle.terrain);
    let (mut low, mut high) = (Vec::new(), Vec::new());
    let (mut radar, mut sonar, mut sight) = (Vec::new(), Vec::new(), Vec::new());
    if !selection.units.is_empty() {
        for unit in state
            .units
            .iter()
            .filter(|u| selection.units.contains(&u.id))
        {
            let at = unit.last.lerp(unit.at, battle.share);
            let def = unit.unit.kind.def();
            for weapon in def.armed() {
                arms(weapon, at, &mut low, &mut high);
            }
            let (far, deep) = sensors(unit);
            if far > 0.0 {
                radar.push((at, far));
            }
            if deep > 0.0 {
                sonar.push((at, deep));
            }
            // For a single one also how far it sees.
            if selection.units.len() == 1 {
                sight.push((at, def.vision));
            }
        }
    }
    let chosen = selection.building.and_then(|id| state.building(id));
    if let Some(b) = chosen {
        let def = b.kind.def();
        arms(def.weapon, b.at, &mut low, &mut high);
        for (reach, list) in [(def.radar, &mut radar), (def.sonar, &mut sonar)] {
            if reach > 0.0 {
                list.push((b.at, reach));
            }
        }
    }
    outline(low, terrain, GUNS, lines);
    outline(high, terrain, FLAK, lines);
    outline(radar, terrain, RADAR, lines);
    outline(sonar, terrain, SONAR, lines);
    outline(sight, terrain, SIGHT, lines);
}

/// By how much the cells of a grid have to grow until there are no more of them than on a map of 32 km.
fn coarser(size: IVec2) -> i32 {
    const MOST: i32 = 1024 * 1024;
    let mut coarse = 1;
    while (size / coarse).element_product() > MOST {
        coarse *= 2;
    }
    coarse
}

/// The edge of what the own side sees now.
fn seen_edge(state: &Snapshot, terrain: &Terrain, lines: &mut Vec<(Vec3, Vec3, Color)>) {
    if state.fog.size == IVec2::ZERO {
        return;
    }
    let coarse = coarser(state.fog.size);
    let size = state.fog.size / coarse;
    let mut cells = Vec::new();
    state.fog.merged(coarse, &mut cells);
    let sees = |x: i32, y: i32| {
        let c = ivec2(x, y).clamp(IVec2::ZERO, size - 1);
        f32::from(cells[(c.y * size.x + c.x) as usize] & SEEN)
    };
    // The mean of the four cells around a corner makes the line go through the middle of steps.
    let corners = size + 1;
    let values = (0..corners.x * corners.y).map(|i| {
        let (x, y) = (i % corners.x, i / corners.x);
        sees(x, y) + sees(x - 1, y) + sees(x, y - 1) + sees(x - 1, y - 1) - 1.99
    });
    let field = Field::new(
        Vec2::ZERO,
        crate::sim::vision::CELL * coarse as f32,
        corners,
        values.collect(),
    );
    field.trace(|a, b| lines.push((lifted(terrain, a), lifted(terrain, b), SIGHT)));
}

/// Neither side is this close to the front any more.
const DEEP: f32 = 1300.0;

/// Where the land and the troops of one's own side meet those of enemies: the line that is as far from the ones as
/// from the others.
fn front(state: &Snapshot, terrain: &Terrain, lines: &mut Vec<(Vec3, Vec3, Color)>) {
    let friends = state.relations.friends[PLAYER as usize];
    let enemies = state.relations.enemies(PLAYER);
    let side = CELL * coarser((terrain.size() / CELL).as_ivec2()) as f32;
    let size = (terrain.size() / side).ceil().as_ivec2();
    let mut near = vec![[f32::MAX; 2]; (size.x * size.y) as usize];
    let mut stands = |c: IVec2, owner: u8| {
        let c = c.clamp(IVec2::ZERO, size - 1);
        let i = (c.y * size.x + c.x) as usize;
        if friends >> owner & 1 != 0 {
            near[i][0] = 0.0;
        } else if enemies >> owner & 1 != 0 {
            near[i][1] = 0.0;
        }
    };
    let works = &state.works;
    for (i, owner) in works.claims.iter().enumerate() {
        let c = ivec2(i as i32 % works.claimed.x, i as i32 / works.claimed.x);
        if *owner == NOBODY {
            continue;
        }
        let at = (c.as_vec2() + 0.5) * CELL;
        if friends >> owner & 1 != 0 || state.fog.knows(at) {
            stands((at / side).as_ivec2(), *owner);
        }
    }
    for unit in state.units.iter().filter(|u| u.unit.kind.fights()) {
        if unit.known() {
            stands((unit.at / side).as_ivec2(), unit.unit.owner);
        }
    }
    spread(&mut near, size, side);
    let values = near.iter().map(|n| (n[1] - n[0]).clamp(-1e4, 1e4));
    let field = Field::new(Vec2::splat(side * 0.5), side, size, values.collect());
    field.trace(|a, b| {
        let c = ((a + b) * 0.5 / side).as_ivec2().min(size - 1);
        if near[(c.y * size.x + c.x) as usize][0] < DEEP {
            lines.push((lifted(terrain, a), lifted(terrain, b), FRONT));
        }
    });
}

/// From cells with 0 the distance in metres to all others, going over neighbours.
fn spread(near: &mut [[f32; 2]], size: IVec2, side: f32) {
    let at = |x: i32, y: i32| (y * size.x + x) as usize;
    let pass = |near: &mut [[f32; 2]], x: i32, y: i32, from: [IVec2; 4]| {
        for d in from {
            let (u, v) = (x + d.x, y + d.y);
            if u < 0 || v < 0 || u >= size.x || v >= size.y {
                continue;
            }
            let step = d.as_vec2().length() * side;
            let other = near[at(u, v)];
            let own = &mut near[at(x, y)];
            *own = [0, 1].map(|i| own[i].min(other[i] + step));
        }
    };
    let before = [ivec2(-1, 0), ivec2(-1, -1), ivec2(0, -1), ivec2(1, -1)];
    for y in 0..size.y {
        (0..size.x).for_each(|x| pass(near, x, y, before));
    }
    for y in (0..size.y).rev() {
        for x in (0..size.x).rev() {
            pass(near, x, y, before.map(|d| -d));
        }
    }
}

/// Colours of steel, oil, chips and ore.
const GOODS: [Color; 4] = [
    Color::linear_rgb(0.75, 0.95, 1.5),
    Color::linear_rgb(1.5, 0.45, 1.3),
    Color::linear_rgb(0.35, 1.7, 0.45),
    Color::linear_rgb(1.6, 0.75, 0.25),
];

/// Lines from where goods are fetched to where they are brought, with dashes that go along.
fn supply(state: &Snapshot, terrain: &Terrain, seconds: f32, gizmos: &mut Gizmos<Ways>) {
    const APART: f32 = 45.0;
    for trip in state.trips.iter().filter(|e| e.owner == PLAYER) {
        let way = trip.to - trip.from;
        let long = way.length();
        if long < 5.0 {
            continue;
        }
        let good = GOODS[usize::from(trip.good.min(3))];
        // Several goods on the same way lie side by side.
        let aside = (way / long).perp() * (f32::from(trip.good) * 3.0 + 2.0);
        let place = |d: f32| {
            let p = trip.from + way * (d / long) + aside;
            p.extend(terrain.top(p) + 2.0).xzy()
        };
        let parts = (long / 30.0).ceil() as i32;
        let line = (0..=parts).map(|i| place(long * i as f32 / parts as f32));
        gizmos.linestrip(line, good.with_alpha(0.3));
        // The more carry it, the longer the dashes are.
        let dash = 6.0 + f32::from(trip.count.min(16)) * 1.8;
        let mut d = seconds * 28.0 % APART;
        while d < long {
            gizmos.line(place(d), place((d + dash).min(long)), good);
            d += APART;
        }
    }
    // Ways that are shut because a convoy was lost there, as red dashes that stand still.
    let place = |id: Entity| {
        let b = state.buildings.iter().find(|b| b.0 == id)?;
        (b.1.owner == PLAYER).then_some(b.1.at)
    };
    let shut = state.works.convoys.shut.iter();
    for way in shut.filter(|s| s.until > state.tick) {
        let (Some(a), Some(b)) = (place(way.from), place(way.to)) else {
            continue;
        };
        let parts = (a.distance(b) / 12.0).ceil().max(1.0) as i32;
        let on = |i: i32| {
            let p = a.lerp(b, i as f32 / parts as f32);
            p.extend(terrain.top(p) + 2.5).xzy()
        };
        for i in (0..parts).step_by(2) {
            gizmos.line(on(i), on(i + 1), DANGER);
        }
    }
}

pub fn draw(
    time: Res<Time>,
    battle: Res<Battle>,
    layers: Res<Layers>,
    sheets: Res<Sheets>,
    mut thin: Gizmos<Reach>,
    mut thick: Gizmos<Front>,
    mut ways: Gizmos<Ways>,
) {
    for (sheet, layer) in sheets.0.iter().zip(Layer::ALL) {
        for (a, b, color) in &sheet.lines {
            if layer == Layer::Front {
                thick.line(*a, *b, *color);
            } else {
                thin.line(*a, *b, *color);
            }
        }
    }
    if layers.has(Layer::Supply) {
        supply(
            &battle.snapshot,
            &battle.terrain,
            time.elapsed_secs(),
            &mut ways,
        );
    }
}

pub fn setup(mut store: ResMut<GizmoConfigStore>) {
    let set = |config: &mut GizmoConfig, width: f32, bias: f32| {
        config.line.width = width;
        config.depth_bias = bias;
        config.render_layers = ON_LAND;
    };
    set(store.config_mut::<Reach>().0, 2.2, -0.001);
    set(store.config_mut::<Front>().0, 6.0, -0.001);
    set(store.config_mut::<Ways>().0, 3.5, -1.0);
}

/// Nothing of a match that is over stays.
pub fn clear(mut sheets: ResMut<Sheets>) {
    *sheets = default();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances_reach_everywhere() {
        let size = ivec2(9, 7);
        let mut near = vec![[f32::MAX; 2]; 63];
        near[0][0] = 0.0;
        near[62][1] = 0.0;
        spread(&mut near, size, CELL);
        assert_eq!(near[8][0], 8.0 * CELL);
        assert_eq!(near[54][1], 8.0 * CELL);
        // The middle is as far from the one corner as from the other.
        let middle = near[3 * 9 + 4];
        assert!((middle[0] - middle[1]).abs() < 1.0);
    }
}

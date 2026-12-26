//! Operations: Ctrl+Q draws an arrow over several places for the chosen group. The list on the left shows who
//! takes part, and gives the word to all of them at once.

use super::lines::{drape, lifted};
use super::select::{Pointer, Selection};
use super::ui::{
    Button, FAINT, LIVELY, Press, Skin, TEXT, Taps, Tip, button, card, sheet, text, view,
};
use super::{Battle, PLAYER};
use crate::sim::groups;
use crate::sim::operations::{Arrow, Job, Operation, Phase, Step};
use crate::sim::orders::Command;
use crate::sim::runner::Runner;
use bevy::prelude::*;

/// What a button of the list does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Deed {
    /// Chooses all its groups.
    Pick,
    Start,
    Together,
    Recall,
    Drop,
}

/// Operations the list has room for.
const ROWS: usize = 6;

/// The next arrow begins an operation of its own, or belongs to the last one that has not started.
#[derive(Resource, Default)]
pub struct Fresh(pub bool);

#[derive(Component)]
pub struct List;
#[derive(Component)]
pub struct Row(usize);
#[derive(Component)]
pub struct Words(usize);

const ARROW: Color = Color::linear_rgb(3.4, 0.9, 0.15);
const FAR: Color = Color::linear_rgb(1.2, 0.35, 0.08);

fn own(battle: &Battle) -> impl Iterator<Item = &Operation> {
    let all = battle.snapshot.operations.all.iter();
    all.filter(|o| o.owner == PLAYER)
}

/// The operation to which the next arrow belongs.
pub fn open(battle: &Battle, fresh: &Fresh) -> Option<u8> {
    let waits = |o: &&Operation| matches!(o.phase, Phase::Gathering | Phase::Ready);
    own(battle)
        .filter(waits)
        .last()
        .map(|o| o.number)
        .filter(|_| !fresh.0)
}

pub fn setup(mut commands: Commands) {
    let place = Node {
        position_type: PositionType::Absolute,
        left: px(116),
        // Under the news.
        top: px(204),
        display: Display::None,
        ..default()
    };
    commands.spawn((List, place)).with_children(|list| {
        list.spawn(sheet()).with_children(|list| {
            for i in 0..ROWS {
                let node = Node {
                    display: Display::None,
                    ..default()
                };
                list.spawn((Row(i), node)).with_children(|row| {
                    let press = |deed| Press::Operation(i, deed);
                    row.spawn((card(290.0, 40.0), button(press(Deed::Pick)), Skin::Key))
                        .with_child((Words(i), text("", 12.0, TEXT)));
                    for (deed, words, tip) in [
                        (Deed::Start, "GO", "All groups go along their arrows"),
                        (
                            Deed::Together,
                            "Same time",
                            "Those with a shorter way leave later, so that all arrive at the same time",
                        ),
                        (Deed::Recall, "Recall", "All go back to where they gathered"),
                        (
                            Deed::Drop,
                            "X",
                            "Forget the plan; the groups go on with what they are doing",
                        ),
                    ] {
                        let tip = Tip(tip.into());
                        row.spawn((card(0.0, 40.0), button(press(deed)), Skin::Switch, tip))
                            .with_child(text(words, 13.0, TEXT));
                    }
                });
            }
            list.spawn((
                card(120.0, 24.0),
                button(Press::NewOperation),
                Skin::Switch,
                Tip("The next arrow begins another operation".into()),
            ))
            .with_child(text("New operation", 12.0, FAINT));
        });
    });
}

pub fn act(
    taps: Res<Taps>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    pointer: Res<Pointer>,
    mut fresh: ResMut<Fresh>,
    mut selection: ResMut<Selection>,
) {
    if taps.has(Press::NewOperation) {
        fresh.0 = !fresh.0;
    }
    if pointer.is_placing() {
        return;
    }
    let deeds = taps.list.iter().filter_map(|t| match t.press {
        Press::Operation(row, deed) => Some((own(&battle).nth(row)?, deed)),
        _ => None,
    });
    for (operation, deed) in deeds {
        let (owner, number) = (PLAYER, operation.number);
        let job = match deed {
            Deed::Pick => {
                let groups = operation.arrows.iter();
                let groups = groups.filter_map(|a| battle.snapshot.groups.find(PLAYER, a.group));
                selection.units = groups.flat_map(|g| g.units.iter().copied()).collect();
                selection.building = None;
                continue;
            }
            Deed::Start => Job::Start { owner, number },
            Deed::Together => Job::Together {
                owner,
                number,
                on: !operation.together,
            },
            Deed::Recall => Job::Recall { owner, number },
            Deed::Drop => Job::Drop { owner, number },
        };
        runner.send(Command::Operation(job));
    }
}

fn about(operation: &Operation, tick: u32) -> String {
    let names: Vec<&str> = operation
        .arrows
        .iter()
        .map(|a| groups::name(a.group))
        .collect();
    let count = |step: Step| operation.arrows.iter().filter(|a| a.step == step).count();
    let all = names.len();
    let state = match operation.phase {
        Phase::Gathering => format!("gathering, {} of {all} ready", count(Step::Ready)),
        Phase::Ready => "ready".into(),
        Phase::Going => {
            let leaves = |a: &Arrow| a.leaves.saturating_sub(tick) / 20;
            let waiting = operation.arrows.iter().filter(|a| a.step == Step::Waiting);
            match waiting.map(leaves).max() {
                Some(seconds) => format!("under way, the last leaves in {seconds} s"),
                None => format!("under way, {} of {all} there", count(Step::There)),
            }
        }
        Phase::Holding => "all there".into(),
    };
    format!(
        "Operation {}   {state}\n{}",
        operation.number,
        names.join(", ")
    )
}

pub fn write(
    battle: Res<Battle>,
    fresh: Res<Fresh>,
    mut list: Single<&mut Node, (With<List>, Without<Row>)>,
    mut rows: Query<(&Row, &mut Node)>,
    mut words: Query<(&Words, &mut Text, &mut TextColor)>,
    mut buttons: Query<&mut Button>,
) {
    if !battle.is_changed() && !fresh.is_changed() {
        return;
    }
    let all: Vec<&Operation> = own(&battle).take(ROWS).collect();
    view(&mut list, !all.is_empty());
    for (row, mut node) in &mut rows {
        view(&mut node, row.0 < all.len());
    }
    if all.is_empty() {
        return;
    }
    for (row, mut text, mut color) in &mut words {
        let Some(operation) = all.get(row.0) else {
            continue;
        };
        let line = about(operation, battle.snapshot.tick);
        if text.0 != line {
            text.0 = line;
        }
        let ready = operation.phase == Phase::Ready;
        color.set_if_neq(TextColor(if ready { LIVELY } else { TEXT }));
    }
    for mut button in &mut buttons {
        let (on, off) = match button.press {
            Press::NewOperation => (fresh.0, false),
            Press::Operation(row, deed) => {
                let Some(operation) = all.get(row) else {
                    continue;
                };
                let gone = matches!(operation.phase, Phase::Going | Phase::Holding);
                match deed {
                    Deed::Start => (false, gone),
                    Deed::Together => (operation.together, gone),
                    Deed::Recall => (false, !gone),
                    Deed::Pick | Deed::Drop => (false, false),
                }
            }
            _ => continue,
        };
        if (button.on, button.off) != (on, off) {
            (button.on, button.off) = (on, off);
        }
    }
}

/// Draws one arrow: its gathering place, the way and the head.
pub(super) fn arrow(
    gizmos: &mut Gizmos,
    terrain: &crate::sim::terrain::Terrain,
    places: &[Vec2],
    size: f32,
    color: Color,
) {
    let [.., before, last] = places else { return };
    let turn = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    let start = Isometry3d::new(lifted(terrain, places[0]), turn);
    gizmos.circle(start, size * 2.5, color);
    for place in &places[1..places.len() - 1] {
        gizmos.circle(
            Isometry3d::new(lifted(terrain, *place), turn),
            size * 0.7,
            color,
        );
    }
    let way = (*last - *before).normalize_or(Vec2::X);
    let neck = *last - way * size * 3.0;
    let side = way.perp() * size;
    // Two lines beside each other look like one thick one.
    for i in 1..places.len() {
        let from = places[i - 1];
        let to = if i + 1 == places.len() {
            neck
        } else {
            places[i]
        };
        let off = (to - from).perp().normalize_or_zero() * size * 0.35;
        for off in [off, -off] {
            drape(gizmos, terrain, &[from + off, to + off], color);
        }
    }
    let head = [
        neck + side * 0.35,
        neck + side * 1.4,
        *last,
        neck - side * 1.4,
        neck - side * 0.35,
    ];
    gizmos.linestrip(head.map(|p| lifted(terrain, p)), color);
}

pub fn show(
    battle: Res<Battle>,
    selection: Res<Selection>,
    rig: Single<&super::camera::Rig>,
    mut gizmos: Gizmos,
) {
    let size = (rig.distance * 0.012).clamp(3.0, 60.0);
    for operation in own(&battle) {
        for a in operation.arrows.iter().filter(|a| a.step != Step::There) {
            let group = battle.snapshot.groups.find(PLAYER, a.group);
            let chosen = !selection.units.is_empty()
                && group.is_some_and(|g| g.units.iter().any(|id| selection.units.contains(id)));
            let color = if chosen { ARROW } else { FAR };
            arrow(&mut gizmos, &battle.terrain, &a.places, size, color);
        }
    }
}

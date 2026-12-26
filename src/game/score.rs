//! Statistics of the match, while it runs and at its end (`MatchStatsController.cs`): a table, and a curve for each
//! side of what its army is worth, what its economy brings and what it has lost.

use super::PLAYER;
use super::ui::{self, FAINT, card, text};
use crate::render::units::COLORS;
use crate::sim::OWNERS;
use crate::sim::runner::Snapshot;
use crate::sim::score::{EVERY, Note};
use crate::sim::units::DT;
use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

/// Pixels of a picture with curves.
const WIDE: usize = 900;
const HIGH: usize = 128;

/// Players in the table; if there are more, only the strongest.
const LINES: usize = 16;

/// What a curve shows: its name and how to read it.
type Curve = (&'static str, fn(&Note) -> f32);

const CURVES: [Curve; 3] = [
    ("Army: worth of all units that can fight, in $", |n| n.army),
    ("Economy: money and goods made in a minute, in $", |n| {
        n.economy
    }),
    (
        "Losses: worth of units and buildings lost so far, in $",
        |n| n.lost,
    ),
];

fn color(owner: usize) -> Color {
    let c = COLORS[owner];
    Color::linear_rgb(c.x, c.y, c.z).mix(&Color::WHITE, 0.3)
}

/// Short form of a large number.
fn short(v: f64) -> String {
    match v {
        v if v >= 1e6 => format!("{:.1} M", v / 1e6),
        v if v >= 1e4 => format!("{:.0} k", v / 1e3),
        v => format!("{v:.0}"),
    }
}

/// The table and the curves on one sheet.
pub fn sheet(all: &mut ChildSpawnerCommands, state: &Snapshot, images: &mut Assets<Image>) {
    let score = &state.score;
    let sides: Vec<usize> = (0..OWNERS)
        .filter(|o| state.outcome.played >> o & 1 != 0 || state.stats.units[*o] > 0)
        .collect();
    let listed = strongest(&sides, |o| {
        let now = score.notes.last().map_or(0.0, |n| n[o].army + n[o].economy);
        (now, score.total[o].earned as f32)
    });
    all.spawn(ui::sheet()).with_children(|sheet| {
        let row = |sheet: &mut ChildSpawnerCommands, cells: &[String], color: Color| {
            sheet.spawn(Node::default()).with_children(|line| {
                for (i, cell) in cells.iter().enumerate() {
                    line.spawn(card(if i == 0 { 62.0 } else { 80.0 }, 22.0))
                        .with_child(text(cell, 14.0, color));
                }
            });
        };
        let heads = [
            "",
            "units",
            "lost",
            "peak $",
            "buildings",
            "lost",
            "lost $",
            "earned",
            "steel",
            "oil",
            "chips",
        ];
        row(sheet, &heads.map(String::from), FAINT);
        for &o in &listed {
            let (total, side) = (&score.total[o], &state.economy.side[o]);
            let name = if o == PLAYER as usize {
                "you".into()
            } else {
                format!("no. {}", o + 1)
            };
            let cells = [
                name,
                total.made.to_string(),
                total.fallen.to_string(),
                short(total.peak.into()),
                total.buildings.to_string(),
                total.collapsed.to_string(),
                short(total.lost),
                short(total.earned),
                side.made[0].to_string(),
                side.made[1].to_string(),
                side.made[2].to_string(),
            ];
            row(sheet, &cells, color(o));
        }
        if listed.len() < sides.len() {
            let more = format!("and {} weaker ones", sides.len() - listed.len());
            sheet
                .spawn(card(0.0, 20.0))
                .with_child(text(more, 13.0, FAINT));
        }
        let minutes = score.notes.len() as f32 * EVERY as f32 * DT / 60.0;
        for (name, value) in CURVES {
            let most = score
                .notes
                .iter()
                .flat_map(|n| sides.iter().map(move |o| value(&n[*o])))
                .fold(1.0, f32::max);
            let picture = images.add(plot(&score.notes, &sides, value, most));
            sheet
                .spawn(Node {
                    justify_content: JustifyContent::SpaceBetween,
                    margin: UiRect::axes(px(6), px(1)),
                    ..default()
                })
                .with_children(|line| {
                    line.spawn(text(name, 13.0, FAINT));
                    let scale = format!("up to {}, {minutes:.0} min", short(most.into()));
                    line.spawn(text(scale, 13.0, FAINT));
                });
            sheet.spawn((
                ImageNode::new(picture),
                Node {
                    width: px(WIDE as f32),
                    height: px(HIGH as f32),
                    margin: UiRect::axes(px(6), px(3)),
                    ..default()
                },
            ));
        }
    });
}

/// You and the strongest others, in the order of their numbers.
fn strongest(sides: &[usize], worth: impl Fn(usize) -> (f32, f32)) -> Vec<usize> {
    let mut list = sides.to_vec();
    if list.len() > LINES {
        list.sort_by(|a, b| {
            let ((a1, a2), (b1, b2)) = (worth(*a), worth(*b));
            let you = |o: usize| o != PLAYER as usize;
            let same = b1.total_cmp(&a1).then(b2.total_cmp(&a2));
            you(*a).cmp(&you(*b)).then(same)
        });
        list.truncate(LINES);
        list.sort_unstable();
    }
    list
}

/// A curve for each side; the highest value touches the top.
fn plot(notes: &[[Note; OWNERS]], sides: &[usize], value: fn(&Note) -> f32, most: f32) -> Image {
    let mut texels = vec![Vec3::new(0.012, 0.017, 0.022); WIDE * HIGH];
    // Quarters of the height, and full minutes.
    for i in 1..4 {
        texels[HIGH * i / 4 * WIDE..][..WIDE].fill(Vec3::splat(0.035));
    }
    let last = notes.len().max(2) - 1;
    let minute = 60.0 / (EVERY as f32 * DT);
    let every = [1.0, 2.0, 5.0, 10.0, 20.0, 60.0]
        .into_iter()
        .map(|m| m * minute)
        .find(|m| last as f32 / m < 16.0)
        .unwrap_or(120.0 * minute);
    let mut at = every;
    while at < last as f32 {
        let x = (at / last as f32 * (WIDE - 1) as f32) as usize;
        (0..HIGH).for_each(|y| texels[y * WIDE + x] = Vec3::splat(0.035));
        at += every;
    }
    for &owner in sides.iter().rev() {
        let color = color(owner).to_linear();
        let color = Vec3::new(color.red, color.green, color.blue);
        let height = |x: usize| {
            let place = x as f32 / (WIDE - 1) as f32 * last as f32;
            let (i, share) = (place as usize, place.fract());
            let note = |i: usize| notes.get(i.min(notes.len().max(1) - 1));
            let read = |i: usize| note(i).map_or(0.0, |n| value(&n[owner]));
            let v = read(i) + (read(i + 1) - read(i)) * share;
            (1.0 - v / most) * (HIGH - 5) as f32 + 2.0
        };
        let mut before = height(0);
        for x in 0..WIDE {
            let now = height(x);
            let (top, bottom) = (before.min(now) - 1.0, before.max(now) + 1.0);
            for y in top.floor().max(0.0) as usize..=(bottom.ceil() as usize).min(HIGH - 1) {
                // How much of the pixel the line covers.
                let y0 = y as f32;
                let cover = (y0 + 0.5).min(bottom) - (y0 - 0.5).max(top);
                let texel = &mut texels[y * WIDE + x];
                *texel = texel.lerp(color, cover.clamp(0.0, 1.0));
            }
            before = now;
        }
    }
    let bytes = texels
        .iter()
        .flat_map(|c| Color::linear_rgb(c.x, c.y, c.z).to_srgba().to_u8_array());
    Image::new(
        Extent3d {
            width: WIDE as u32,
            height: HIGH as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        bytes.collect(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_table_keeps_you_and_the_strongest() {
        let few = strongest(&[1, 2, 5], |_| (0.0, 0.0));
        assert_eq!(few, [1, 2, 5]);
        let all: Vec<usize> = (0..OWNERS).collect();
        let list = strongest(&all, |o| (o as f32, 0.0));
        assert_eq!(list.len(), LINES);
        assert_eq!((list[0], list[1]), (0, OWNERS + 1 - LINES));
    }

    #[test]
    fn curves_need_no_minimum_of_notes() {
        for count in [0, 1, 2, 5000] {
            let notes = vec![[Note::default(); OWNERS]; count];
            let image = plot(&notes, &[0, 1], |n| n.army, 1.0);
            assert_eq!(image.data.unwrap().len(), WIDE * HIGH * 4);
        }
        assert_eq!(short(1_234_567.0), "1.2 M");
        assert_eq!(short(950.0), "950");
    }
}

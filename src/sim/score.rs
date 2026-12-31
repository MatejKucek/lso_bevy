//! How the match goes for each side, noted once every five seconds (`MatchStats.cs`): what its army is worth, what
//! its economy brings forth and what it has lost. Only for the player's eyes; nothing in the battle asks for it.

use super::economy::Economy;
use super::units::{Cost, DT, Goods, TICKS};
use super::{Building, Events, OWNERS, Stats, Unit};
use bevy::prelude::*;
use rayon::prelude::*;
use std::sync::Arc;

/// Ticks between two notes.
pub const EVERY: u32 = 5 * TICKS as u32;
/// Notes over which the output of the economy is averaged: a minute.
const MINUTE: usize = 12;
/// What steel, oil and chips are worth in money: their usual prices on the market.
const WORTH: Goods = [8, 9, 20];

/// One side at one moment. All worth is in money.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Note {
    /// Units that can fight.
    pub army: f32,
    /// Money and goods brought forth in the last minute.
    pub economy: f32,
    /// Units and buildings lost since the start.
    pub lost: f32,
}

/// One side since the start.
#[derive(Clone, Copy, Default, PartialEq, Debug, serde::Serialize)]
pub struct Total {
    /// Units it was given or has made.
    pub made: u32,
    pub fallen: u32,
    pub buildings: u32,
    pub collapsed: u32,
    /// Money earned.
    pub earned: f64,
    pub lost: f64,
    /// Highest worth of its army.
    pub peak: f32,
}

#[derive(Resource, Clone, Default, serde::Serialize)]
pub struct Score {
    /// Shared with the picture, which only reads it.
    #[serde(skip)]
    pub notes: Arc<Vec<[Note; OWNERS]>>,
    pub total: super::Each<Total>,
    ticks: u32,
    /// All that has been brought forth, at each note of the last minute.
    #[serde(skip)]
    output: Vec<[f64; OWNERS]>,
}

pub fn worth(cost: &Cost) -> f64 {
    let goods = cost.goods.iter().zip(WORTH).map(|(n, w)| n * w);
    f64::from(cost.money + goods.sum::<i32>())
}

pub fn keep(
    events: Res<Events>,
    stats: Res<Stats>,
    economy: Res<Economy>,
    mut score: ResMut<Score>,
    units: Query<&Unit>,
    buildings: Query<&Building>,
) {
    let score = &mut *score;
    for death in &events.deaths {
        score.total[death.owner as usize].lost += worth(&death.kind.def().cost);
    }
    for fallen in &events.collapses {
        let total = &mut score.total[fallen.owner as usize];
        total.collapsed += 1;
        total.lost += worth(&fallen.kind.def().cost);
    }
    for (total, side) in score.total.iter_mut().zip(economy.side.iter()) {
        total.earned += side.income[0] * f64::from(DT);
    }
    score.ticks += 1;
    if !(score.ticks - 1).is_multiple_of(EVERY) {
        return;
    }
    let mut notes = [Note::default(); OWNERS];
    if let Some(units) = units.contiguous_iter().unwrap().next() {
        let sums = units
            .par_chunks(8192)
            .map(|units| {
                let mut sums = [0i64; OWNERS];
                for unit in units.iter().filter(|u| u.kind.fights()) {
                    sums[unit.owner as usize] += worth(&unit.kind.def().cost) as i64;
                }
                sums
            })
            .reduce(|| [0; OWNERS], |a, b| std::array::from_fn(|i| a[i] + b[i]));
        for (note, sum) in notes.iter_mut().zip(sums) {
            note.army = sum as f32;
        }
    }
    let mut standing = [0; OWNERS];
    for b in buildings.iter().filter(|b| b.done) {
        standing[b.owner as usize] += 1;
    }
    let output = std::array::from_fn(|i| {
        let made = economy.side[i].made.iter().zip(WORTH);
        score.total[i].earned + made.map(|(n, w)| f64::from(n * w)).sum::<f64>()
    });
    if score.output.len() > MINUTE {
        score.output.remove(0);
    }
    score.output.push(output);
    let span = (score.output.len() - 1).max(1) as f64 / MINUTE as f64;
    for (i, note) in notes.iter_mut().enumerate() {
        let total = &mut score.total[i];
        note.economy = ((output[i] - score.output[0][i]) / span) as f32;
        note.lost = total.lost as f32;
        total.fallen = stats.lost[i];
        total.made = stats.units[i] + stats.lost[i];
        total.buildings = total.buildings.max(standing[i]);
        total.peak = total.peak.max(note.army);
    }
    Arc::make_mut(&mut score.notes).push(notes);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::{Scenario, Settings};

    #[test]
    fn losses_and_armies_add_up() {
        let mut sim = Scenario::Clash(150).start(Settings::default());
        let mut lost = [0.0; OWNERS];
        for _ in 0..12 * EVERY {
            sim.step();
            for death in &sim.world.resource::<Events>().deaths {
                lost[death.owner as usize] += worth(&death.kind.def().cost);
            }
        }
        let score = sim.world.resource::<Score>().clone();
        assert_eq!(score.notes.len(), 12);
        assert!(lost[0] > 0.0 && lost[1] > 0.0, "nobody fell");
        for (owner, lost) in lost.into_iter().enumerate() {
            assert_eq!(score.total[owner].lost, lost);
        }
        let first = score.notes[0][0];
        let last = score.notes[11][0];
        assert_eq!((first.lost, first.army), (0.0, score.total[0].peak));
        assert!(last.army < first.army);
        assert_eq!(score.total[0].made, 150);
    }

    #[test]
    fn a_working_economy_has_an_output() {
        let mut sim = Scenario::Skirmish.start(Settings::default());
        (0..8 * EVERY).for_each(|_| sim.step());
        let score = sim.world.resource::<Score>();
        let note = score.notes.last().unwrap()[0];
        // The buildings at the start bring about 7 $ in a second.
        assert!(note.economy > 300.0, "{note:?}");
        assert!(score.total[0].earned > 200.0, "{:?}", score.total[0]);
        assert!(score.total[0].buildings > 5);
    }
}

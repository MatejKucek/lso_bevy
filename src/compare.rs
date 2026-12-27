//! `shot ... compare:N`: the same moment with and without rays. The kinds of light take turns, so that a graphics card
//! that gets warm or slows down is not held against one of them; each gets a picture, and all numbers go into a file.
//! With 0 turns there are only pictures.

use super::Shot;
use bevy::app::AppExit;
use bevy::diagnostic::DiagnosticsStore;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::PollType;
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::view::window::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use bevy::render::{Render, RenderApp, RenderSystems};
use lso_bevy::game::Battle;
use lso_bevy::game::menu::Options;
use lso_bevy::render::mass::Mass;
use lso_bevy::render::rays::Rays;
use lso_bevy::sim::runner::Runner;
use std::fmt::Write;
use std::time::Instant;

/// Seconds after a change that are not measured: textures are made anew, and shapes for the rays.
const SETTLES: f32 = 0.7;
const MEASURES: f32 = 1.3;

#[derive(Resource)]
struct Turns {
    /// The match goes on while it is measured.
    live: bool,
    /// Seconds before the first one, and for which each is measured.
    warm: f32,
    measures: f32,
    list: Vec<Rays>,
    now: usize,
    since: f32,
    frames: Vec<f32>,
    /// The longest frame right after a change.
    hitch: f32,
    /// For each pass when it was last heard of, and how long it took.
    passes: HashMap<String, (Option<Instant>, Vec<f32>)>,
    stage: Step,
    report: String,
}

#[derive(PartialEq)]
enum Step {
    Warm,
    Settle,
    Measure,
    /// Waits for the picture.
    Picture,
    Next,
}

pub fn add(app: &mut App, turns: &str, warm: f32) {
    let (count, live) = match turns.split_once(':') {
        Some((count, "live")) => (count, true),
        _ => (turns, false),
    };
    let count: usize = count.parse().unwrap_or(1);
    let list = (0..count.max(1)).flat_map(|turn| {
        let mut all = Rays::ALL;
        if turn % 2 == 1 {
            all.reverse();
        }
        all
    });
    app.insert_resource(Turns {
        live,
        warm,
        measures: if count == 0 { 0.1 } else { MEASURES },
        list: list.collect(),
        now: 0,
        since: 0.0,
        frames: Vec::new(),
        hitch: 0.0,
        passes: HashMap::default(),
        stage: Step::Warm,
        report: "turn\trays\tframes\tp50\tp95\tp99\thitch\tgpu\tpasses\n".into(),
    })
    .add_systems(Last, go);
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render.add_systems(Render, wait.in_set(RenderSystems::Cleanup));
    }
}

/// Without a window nothing keeps the processor from handing over more pictures than the graphics card can draw, and
/// what is measured would be seconds old. So the last picture but one has to be finished, as with a window.
fn wait(
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut last: Local<Option<wgpu::SubmissionIndex>>,
) {
    let now = queue.submit([]);
    if let Some(last) = last.replace(now) {
        let until = PollType::Wait {
            submission_index: Some(last),
            timeout: None,
        };
        device.poll(until).ok();
    }
}

fn at(list: &mut [f32], share: f32) -> f32 {
    list.sort_by(f32::total_cmp);
    let i = (list.len().max(1) - 1) as f32 * share;
    list.get(i as usize).copied().unwrap_or(0.0)
}

fn go(
    mut commands: Commands,
    real: Res<Time<Real>>,
    mut game: ResMut<Time<Virtual>>,
    (battle, runner): (Option<Res<Battle>>, Option<Res<Runner>>),
    mass: Option<Res<Mass>>,
    passes: Res<DiagnosticsStore>,
    shot: Res<Shot>,
    mut options: ResMut<Options>,
    mut turns: ResMut<Turns>,
    mut exit: MessageWriter<AppExit>,
) {
    let turns = &mut *turns;
    let (Some(_), Some(runner)) = (&battle, &runner) else {
        return;
    };
    turns.since += real.delta_secs();
    match turns.stage {
        Step::Warm => {
            if turns.since < turns.warm {
                return;
            }
            if !turns.live {
                runner.pause(true);
                game.pause();
            }
            options.rays = turns.list[0];
            (turns.stage, turns.since) = (Step::Settle, 0.0);
        }
        Step::Settle => {
            turns.hitch = turns.hitch.max(real.delta_secs() * 1000.0);
            if turns.since < SETTLES {
                return;
            }
            turns.frames.clear();
            turns.passes.clear();
            for pass in passes.iter() {
                let last = pass.measurement().map(|m| m.time);
                turns
                    .passes
                    .insert(pass.path().as_str().into(), (last, Vec::new()));
            }
            (turns.stage, turns.since) = (Step::Measure, 0.0);
        }
        Step::Measure => {
            turns.frames.push(real.delta_secs() * 1000.0);
            for pass in passes.iter() {
                let Some(new) = pass.measurement() else {
                    continue;
                };
                let entry = turns.passes.entry_ref(pass.path().as_str()).or_default();
                if entry.0 != Some(new.time) {
                    *entry = (Some(new.time), std::mem::take(&mut entry.1));
                    entry.1.push(new.value as f32);
                }
            }
            if turns.since < turns.measures {
                return;
            }
            let rays = turns.list[turns.now];
            let mut list: Vec<(f32, String)> = turns
                .passes
                .iter_mut()
                .filter(|(_, p)| p.1.len() > 10)
                .filter_map(|(name, p)| {
                    let name = name.strip_suffix("/elapsed_gpu")?;
                    let name = name.strip_prefix("render/").unwrap_or(name);
                    Some((at(&mut p.1, 0.5), name.to_owned()))
                })
                .collect();
            list.sort_by(|a, b| b.0.total_cmp(&a.0));
            // The light of the sky is worked out anew now and then, whether there are rays or not.
            let steady = list.iter().filter(|p| !p.1.starts_with("lightprobe"));
            let all: f32 = steady.map(|p| p.0).sum();
            let frames = &mut turns.frames;
            let count = frames.len();
            let [p50, p95, p99] = [0.5, 0.95, 0.99].map(|s| at(frames, s));
            let turn = turns.now / Rays::ALL.len();
            write!(
                turns.report,
                "{turn}\t{}\t{count}\t{p50:.3}\t{p95:.3}\t{p99:.3}\t{:.1}\t{all:.3}\t",
                rays.word(),
                std::mem::take(&mut turns.hitch)
            )
            .ok();
            for (ms, name) in &list {
                write!(turns.report, "{name}={ms:.3} ").ok();
            }
            turns.report.push('\n');
            turns.since = 0.0;
            // The last turn is the one that is shown.
            if turns.now + Rays::ALL.len() < turns.list.len() {
                turns.stage = Step::Next;
                return;
            }
            turns.stage = Step::Picture;
            let file = shot.file.replace(".png", &format!("_{}.png", rays.word()));
            commands
                .spawn(Screenshot::image(shot.target.clone()))
                .observe(save_to_disk(file))
                .observe(|_: On<ScreenshotCaptured>, mut turns: ResMut<Turns>| {
                    turns.stage = Step::Next;
                });
        }
        Step::Picture => {}
        Step::Next => {
            turns.now += 1;
            turns.since = 0.0;
            if let Some(rays) = turns.list.get(turns.now) {
                options.rays = *rays;
                turns.stage = Step::Settle;
                return;
            }
            let (drawn, copied) = mass.map_or((0, 0), |m| (m.drawn, m.copied));
            println!("{}drawn {drawn}, for rays {copied}", turns.report);
            std::fs::write(shot.file.replace(".png", ".tsv"), &turns.report).ok();
            exit.write(AppExit::Success);
        }
    }
}

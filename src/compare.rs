//! `shot ... compare:N`: the same moment with and without rays, or with `compare:N:dlss` with and without DLSS. They
//! take turns, so that a graphics card that gets warm or slows down is not held against one of them; each gets a
//! picture, and all numbers go into a file. With 0 turns there are only pictures.
//!
//! `pan:M` lets the camera swing from side to side meanwhile, M metres in each frame. All pictures are taken at the same
//! place of its way: what pictures leave behind in the next one is only to be seen while something moves.

use super::Shot;
use bevy::app::AppExit;
use bevy::diagnostic::DiagnosticsStore;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::PollType;
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::view::window::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::transform::TransformSystems;
use lso_bevy::game::Battle;
use lso_bevy::game::camera::Rig;
use lso_bevy::game::menu::Options;
use lso_bevy::render::dlss::Dlss;
use lso_bevy::render::mass::Mass;
use lso_bevy::render::rays::Rays;
use lso_bevy::sim::runner::Runner;
use std::fmt::Write;
use std::time::Instant;

/// Seconds after a change that are not measured: textures are made anew, and shapes for the rays.
const SETTLES: f32 = 0.7;
const MEASURES: f32 = 1.3;
/// Frames for which the camera swings to one side.
const SWING: u32 = 48;
/// How many frames in a row have to come within how many milliseconds before a picture is taken of something that moves.
/// After a long one everything has leapt, and DLSS has nothing to go by.
const CALM: (u32, f32) = (24, 40.0);
/// Seconds after which it is taken all the same.
const PATIENCE: f32 = 6.0;

/// What is compared: one of the two changes from turn to turn.
#[derive(Clone, Copy)]
enum Kind {
    Rays(Rays),
    Dlss(Dlss),
}

impl Kind {
    fn choose(self, options: &mut Options) {
        match self {
            Kind::Rays(rays) => options.rays = rays,
            Kind::Dlss(dlss) => options.dlss = dlss,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Kind::Rays(rays) => rays.word(),
            Kind::Dlss(dlss) => dlss.word(),
        }
    }
}

#[derive(Resource)]
struct Turns {
    /// The match goes on while it is measured.
    live: bool,
    /// Seconds before the first one, and for which each is measured.
    warm: f32,
    measures: f32,
    list: Vec<Kind>,
    /// How many of them make up a turn.
    kinds: usize,
    now: usize,
    since: f32,
    frames: Vec<f32>,
    /// The longest frame right after a change.
    hitch: f32,
    /// Frames since the last long one.
    calm: u32,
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
    /// Waits until the camera is where the picture is to be taken.
    Pose,
    /// Waits for the picture.
    Picture,
    Next,
}

/// The way of the camera.
#[derive(Resource)]
struct Pan {
    metres: f32,
    start: Option<Rig>,
    frame: u32,
}

impl Pan {
    /// Whether it is in the middle of its way, on the way to the right.
    fn is_there(&self) -> bool {
        self.metres == 0.0 || self.frame % (2 * SWING) == SWING / 2
    }
}

fn swing(
    mut pan: ResMut<Pan>,
    battle: Option<Res<Battle>>,
    rig: Single<(&mut Rig, &mut Transform)>,
) {
    let Some(battle) = battle.filter(|_| pan.metres != 0.0) else {
        return;
    };
    let (mut rig, mut place) = rig.into_inner();
    let start = *pan.start.get_or_insert(*rig);
    pan.frame += 1;
    let far = pan.frame % (2 * SWING);
    let far = far.min(2 * SWING - far) as f32 - SWING as f32 * 0.5;
    *rig = start;
    rig.focus += Vec2::from_angle(-start.yaw) * far * pan.metres;
    *place = rig.place(|p| battle.terrain.top(p));
}

pub fn add(app: &mut App, turns: &str, pan: f32, warm: f32) {
    let words: Vec<&str> = turns.split(':').collect();
    let live = words.contains(&"live");
    let count: usize = words[0].parse().unwrap_or(1);
    let kinds: Vec<Kind> = if words.contains(&"dlss") {
        Dlss::ALL.map(Kind::Dlss).to_vec()
    } else {
        Rays::ALL.map(Kind::Rays).to_vec()
    };
    let list = (0..count.max(1)).flat_map(|turn| {
        let mut all = kinds.clone();
        if turn % 2 == 1 {
            all.reverse();
        }
        all
    });
    app.insert_resource(Pan {
        metres: pan,
        start: None,
        frame: 0,
    })
    .add_systems(PostUpdate, swing.before(TransformSystems::Propagate));
    app.insert_resource(Turns {
        live,
        warm,
        measures: if count == 0 { 0.1 } else { MEASURES },
        list: list.collect(),
        kinds: kinds.len(),
        now: 0,
        since: 0.0,
        frames: Vec::new(),
        hitch: 0.0,
        calm: 0,
        passes: HashMap::default(),
        stage: Step::Warm,
        report: "turn\tkind\tframes\tp50\tp95\tp99\thitch\tgpu\tpasses\n".into(),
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
    (shot, pan): (Res<Shot>, Res<Pan>),
    mut options: ResMut<Options>,
    mut turns: ResMut<Turns>,
    mut exit: MessageWriter<AppExit>,
) {
    let turns = &mut *turns;
    let (Some(_), Some(runner)) = (&battle, &runner) else {
        return;
    };
    turns.since += real.delta_secs();
    turns.calm = if real.delta_secs() * 1000.0 < CALM.1 {
        turns.calm + 1
    } else {
        0
    };
    match turns.stage {
        Step::Warm => {
            if turns.since < turns.warm {
                return;
            }
            if !turns.live {
                runner.pause(true);
                game.pause();
            }
            turns.list[0].choose(&mut options);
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
            let kind = turns.list[turns.now];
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
            let turn = turns.now / turns.kinds;
            write!(
                turns.report,
                "{turn}\t{}\t{count}\t{p50:.3}\t{p95:.3}\t{p99:.3}\t{:.1}\t{all:.3}\t",
                kind.word(),
                std::mem::take(&mut turns.hitch)
            )
            .ok();
            for (ms, name) in &list {
                write!(turns.report, "{name}={ms:.3} ").ok();
            }
            turns.report.push('\n');
            turns.since = 0.0;
            // The last turn is the one that is shown.
            let last = turns.now + turns.kinds >= turns.list.len();
            turns.stage = if last { Step::Pose } else { Step::Next };
        }
        Step::Pose => {
            let calm = turns.calm >= CALM.0 || turns.since > PATIENCE;
            if !pan.is_there() || !calm {
                return;
            }
            if turns.calm < CALM.0 {
                println!("{}: frames never got calm", turns.list[turns.now].word());
            }
            turns.stage = Step::Picture;
            let word = turns.list[turns.now].word();
            let file = shot.file.replace(".png", &format!("_{word}.png"));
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
            if let Some(kind) = turns.list.get(turns.now) {
                kind.choose(&mut options);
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

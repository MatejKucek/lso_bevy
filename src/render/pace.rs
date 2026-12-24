//! In which order the work of a frame is done.

use bevy::app::SubApp;
use bevy::core_pipeline::{Core2d, Core3d};
use bevy::ecs::schedule::{ScheduleLabel, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::render::renderer::RenderGraph;
use bevy::render::{ExtractSchedule, Render, RenderApp};

/// The engine hands every system to another thread. Of the few hundred in a frame nearly all only look whether
/// something has changed, and handing over and waiting costs more than that, much more while the battle keeps all
/// threads busy. So they run one after the other; the game and the drawing remain on two threads.
pub fn one_by_one(app: &mut App) {
    let main = app.main_mut();
    calm(main, First);
    calm(main, PreUpdate);
    calm(main, StateTransition);
    calm(main, FixedFirst);
    calm(main, FixedPreUpdate);
    calm(main, FixedUpdate);
    calm(main, FixedPostUpdate);
    calm(main, FixedLast);
    calm(main, Update);
    calm(main, SpawnScene);
    calm(main, PostUpdate);
    calm(main, Last);
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        calm(render, ExtractSchedule);
        calm(render, Render);
        calm(render, RenderGraph);
        calm(render, Core2d);
        calm(render, Core3d);
    }
}

fn calm(app: &mut SubApp, label: impl ScheduleLabel) {
    app.edit_schedule(label, |schedule| {
        schedule.set_executor(SingleThreadedExecutor::new());
    });
}

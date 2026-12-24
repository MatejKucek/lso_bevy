//! Data that changes every frame goes straight into a GPU buffer that exists already, instead of through a new
//! copy of the whole buffer asset.

use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::renderer::RenderQueue;
use bevy::render::storage::{GpuShaderBuffer, ShaderBuffer};
use bevy::render::{ExtractSchedule, MainWorld, Render, RenderApp, RenderSystems};
use bytemuck::NoUninit;

/// Writes for the next picture. A buffer must be large enough for what is written to it.
#[derive(Resource, Default)]
pub struct Uploads {
    /// Buffer, place of the first byte in it, and the bytes.
    list: Vec<(AssetId<ShaderBuffer>, usize, Vec<u8>)>,
    /// Memory of earlier frames, used again.
    spare: Vec<Vec<u8>>,
}

impl Uploads {
    /// Writes `parts`, one after the other, to the start of `buffer`.
    pub fn write<'a, T: NoUninit>(
        &mut self,
        buffer: &Handle<ShaderBuffer>,
        parts: impl IntoIterator<Item = &'a [T]>,
    ) {
        self.write_at(buffer, 0, parts);
    }

    /// The same from this byte on.
    pub fn write_at<'a, T: NoUninit>(
        &mut self,
        buffer: &Handle<ShaderBuffer>,
        from: usize,
        parts: impl IntoIterator<Item = &'a [T]>,
    ) {
        let mut bytes = self.spare.pop().unwrap_or_default();
        bytes.clear();
        for part in parts {
            bytes.extend_from_slice(bytemuck::cast_slice(part));
        }
        self.list.push((buffer.id(), from, bytes));
    }
}

pub struct UploadPlugin;

impl Plugin for UploadPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Uploads>();
        app.sub_app_mut(RenderApp)
            .init_resource::<Uploads>()
            .add_systems(ExtractSchedule, fetch)
            .add_systems(Render, send.in_set(RenderSystems::PrepareResources));
    }
}

fn fetch(mut game: ResMut<MainWorld>, mut own: ResMut<Uploads>) {
    let mut game = game.resource_mut::<Uploads>();
    own.list.append(&mut game.list);
    std::mem::swap(&mut own.spare, &mut game.spare);
}

fn send(
    mut uploads: ResMut<Uploads>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    queue: Res<RenderQueue>,
) {
    let uploads = &mut *uploads;
    for (id, from, bytes) in std::mem::take(&mut uploads.list) {
        // A buffer that is not there yet gets the next frame's data.
        if let Some(target) = buffers.get(id)
            && (from + bytes.len()) as u64 <= target.buffer.size()
            && !bytes.is_empty()
        {
            queue.write_buffer(&target.buffer, from as u64, &bytes);
        }
        uploads.spare.push(bytes);
    }
}

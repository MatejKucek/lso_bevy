//! In place of `build.rs` where there is no Vulkan: nothing can be built, so the player cannot choose rays.

use bevy::render::render_resource::{Buffer, CommandEncoder, Tlas};
use bevy::render::renderer::RenderDevice;
use wgpu::AccelerationStructureFlags;

pub const THING: u64 = 64;
pub const FLAGS: AccelerationStructureFlags = AccelerationStructureFlags::PREFER_FAST_TRACE;

pub fn works(_: &RenderDevice) -> bool {
    false
}

pub fn scratch(_: &RenderDevice, _: &Buffer, _: u32) -> Option<Buffer> {
    None
}

pub fn build(_: &mut CommandEncoder, _: &mut Tlas, _: &Buffer, _: u32, _: &Buffer) -> Option<()> {
    None
}

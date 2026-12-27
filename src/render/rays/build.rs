//! Builds the structure that rays search from a list of things that the graphics card has written itself. The
//! graphics library only offers to do that with a list made on the processor, one entry for each unit in every
//! frame; so this goes one level below it. After `tlas_build.rs` of `bevy_solari` (MIT or Apache 2.0).

use bevy::render::render_resource::{Blas, Buffer, BufferUsages, CommandEncoder, Tlas};
use bevy::render::renderer::RenderDevice;
use wgpu::hal::{self, CommandEncoder as _, Device as _, api::Vulkan};
use wgpu::{AccelerationStructureFlags, BufferUses};

/// Bytes of one thing in the list, as Vulkan wants it.
pub const THING: u64 = 64;
pub const FLAGS: AccelerationStructureFlags = AccelerationStructureFlags::PREFER_FAST_TRACE;

/// Whether the device can do this at all.
pub fn works(device: &RenderDevice) -> bool {
    // SAFETY: the handle is only looked at and dropped at once.
    unsafe { device.wgpu_device().as_hal::<Vulkan>() }.is_some()
}

/// Memory the card needs while it builds from `count` things.
pub fn scratch(device: &RenderDevice, things: &Buffer, count: u32) -> Option<Buffer> {
    let device = device.wgpu_device();
    // SAFETY: both handles are only read, and dropped before the end.
    let made = unsafe {
        let own = device.as_hal::<Vulkan>()?;
        let list = things.as_hal::<Vulkan>()?;
        let entries =
            hal::AccelerationStructureEntries::Instances(hal::AccelerationStructureInstances {
                buffer: Some(&*list),
                offset: 0,
                count,
            });
        let sizes = own.get_acceleration_structure_build_sizes(
            &hal::GetAccelerationStructureBuildSizesDescriptor {
                entries: &entries,
                flags: FLAGS,
            },
        );
        let size = sizes.build_scratch_size;
        let buffer = own.create_buffer(&hal::BufferDescriptor {
            label: Some("rays_scratch"),
            size,
            usage: BufferUses::ACCELERATION_STRUCTURE_SCRATCH,
            memory_flags: hal::MemoryFlags::empty(),
        });
        (buffer.ok()?, size)
    };
    let (buffer, size) = made;
    let descriptor = wgpu::BufferDescriptor {
        label: Some("rays_scratch"),
        size,
        usage: BufferUsages::STORAGE,
        mapped_at_creation: false,
    };
    // SAFETY: made by this device a moment ago, and as the descriptor says.
    Some(unsafe { device.create_buffer_from_hal::<Vulkan>(buffer, &descriptor) }.into())
}

/// Builds `tlas` from the first `count` things. `things` and `scratch` must have been handed over for this use on an
/// earlier encoder of the same frame, `encoder` must be empty, and all shapes the list points at must be built and
/// stay alive for as long as something is drawn with it.
pub fn build(
    encoder: &mut CommandEncoder,
    tlas: &mut Tlas,
    things: &Buffer,
    count: u32,
    scratch: &Buffer,
) -> Option<()> {
    // SAFETY: the guards must not live while the encoder records (wgpu issue 10191), the buffers do: the caller holds
    // both. All of it belongs to the same device.
    unsafe {
        let place = |buffer: &Buffer| {
            let guard = buffer.as_hal::<Vulkan>()?;
            Some(std::ptr::from_ref(&*guard))
        };
        let (list, room) = (&*place(things)?, &*place(scratch)?);
        let goal = tlas.as_hal::<Vulkan>()?;
        let entries =
            hal::AccelerationStructureEntries::Instances(hal::AccelerationStructureInstances {
                buffer: Some(list),
                offset: 0,
                count,
            });
        let descriptor = hal::BuildAccelerationStructureDescriptor {
            entries: &entries,
            mode: hal::AccelerationStructureBuildMode::Build,
            flags: FLAGS,
            source_acceleration_structure: None,
            destination_acceleration_structure: &*goal,
            scratch_buffer: room,
            scratch_buffer_offset: 0,
        };
        use hal::AccelerationStructureUses as Uses;
        let wait = |from, to| hal::AccelerationStructureBarrier {
            usage: hal::StateTransition { from, to },
        };
        encoder.as_hal_mut::<Vulkan, _, _>(|encoder| {
            let encoder = encoder?;
            // The last frame may still be looking into it, and shapes may just have been built.
            encoder.place_acceleration_structure_barrier(wait(
                Uses::SHADER_INPUT | Uses::BUILD_OUTPUT,
                Uses::BUILD_OUTPUT | Uses::BUILD_INPUT,
            ));
            encoder.build_acceleration_structures(1, [descriptor]);
            encoder
                .place_acceleration_structure_barrier(wait(Uses::BUILD_OUTPUT, Uses::SHADER_INPUT));
            Some(())
        })?;
    }
    // SAFETY: it was built just now. Without this the graphics library would not let shaders use it.
    unsafe {
        encoder.mark_acceleration_structures_built(std::iter::empty::<&Blas>(), [&*tlas]);
    }
    Some(())
}

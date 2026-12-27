//! What rays can hit. The models of `Mass` have one shape for each of their frames, made once; the pieces of the land
//! have one each. Which copies of the models stand where in a frame is worked out on the graphics card from the same
//! list the picture is drawn from.

use super::super::mass::Solids;
use super::build;
use super::{Frame, SHADER_PLACE};
use bevy::mesh::VertexFormat;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::mesh::{RenderMesh, RenderMeshBufferInfo, allocator::MeshAllocator};
use bevy::render::render_asset::{ExtractedAssets, RenderAssets};
use bevy::render::render_resource::binding_types::{
    storage_buffer_read_only_sized, storage_buffer_sized, uniform_buffer_sized,
};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue};
use bevy::render::storage::GpuShaderBuffer;
use bytemuck::{Pod, Zeroable};
use std::num::NonZeroU64;
use std::sync::Arc;
use wgpu::{BufferTransition, BufferUses};

/// Number of the land among the kinds of things, as in `rays.wesl`.
const LAND: u32 = 0xff_ffff;
/// Triangle corners that are built in one go: each needs memory only while that lasts.
const AT_ONCE: usize = 3_000_000;
/// Frames after which nothing that is being drawn still uses an old shape.
const LINGERS: u32 = 4;

/// One thing in the list of the graphics card.
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Place {
    /// Three rows of a matrix.
    rows: [[f32; 4]; 3],
    kind_and_mask: u32,
    flags: u32,
    shape: u64,
}

/// What a kind of model is made of, as in `rays_place.wesl`.
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct SolidGpu {
    /// Where the addresses of its shapes begin.
    shapes: u32,
    vertices: u32,
    points: u32,
    paint: u32,
    first: u32,
    kind: u32,
    picture: u32,
    high: f32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Work {
    /// Things of the land, which come first; copies; and stretches of copies of the same kind.
    land: u32,
    copies: u32,
    stretches: u32,
    seconds: f32,
}

#[derive(Resource)]
pub struct Scene {
    layout: BindGroupLayoutDescriptor,
    place: CachedComputePipelineId,
    solids: Option<Arc<Solids>>,
    /// Kept so that they live; the list only holds their addresses.
    shapes: Vec<Blas>,
    land: HashMap<AssetId<Mesh>, Blas>,
    old: Vec<(u32, Blas)>,
    frame: u32,
    pub kinds: Option<Buffer>,
    addresses: Option<Buffer>,
    pub stretches: Buffer,
    work: Buffer,
    things: Option<Buffer>,
    scratch: Option<Buffer>,
    pub tlas: Option<Tlas>,
    /// Goes up when `tlas` or `kinds` is another one.
    pub version: u32,
    room: u32,
    count: u32,
    land_count: u32,
    copies: u32,
    /// Triangles in all shapes of models, for the report.
    pub triangles: usize,
}

/// Longest list of stretches: the models are far fewer, and each has one or two.
const STRETCHES: u64 = 8192;

impl FromWorld for Scene {
    fn from_world(world: &mut World) -> Self {
        let layout = BindGroupLayoutDescriptor::new(
            "rays_place",
            &BindGroupLayoutEntries::sequential(
                ShaderStages::COMPUTE,
                (
                    storage_buffer_read_only_sized(false, None),
                    storage_buffer_read_only_sized(false, None),
                    storage_buffer_read_only_sized(false, None),
                    storage_buffer_read_only_sized(false, None),
                    storage_buffer_sized(false, None),
                    uniform_buffer_sized(false, NonZeroU64::new(size_of::<Work>() as u64)),
                ),
            ),
        );
        let shader = world.resource::<AssetServer>().load(SHADER_PLACE);
        let place =
            world
                .resource::<PipelineCache>()
                .queue_compute_pipeline(ComputePipelineDescriptor {
                    label: Some("rays_place".into()),
                    layout: vec![layout.clone()],
                    shader,
                    entry_point: Some("place".into()),
                    ..default()
                });
        let device = world.resource::<RenderDevice>();
        let buffer = |label, size, usage| {
            device.create_buffer(&BufferDescriptor {
                label: Some(label),
                size,
                usage: usage | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        Self {
            layout,
            place,
            solids: None,
            shapes: Vec::new(),
            land: HashMap::default(),
            old: Vec::new(),
            frame: 0,
            kinds: None,
            addresses: None,
            stretches: buffer("rays_stretches", STRETCHES * 8, BufferUsages::STORAGE),
            work: buffer("rays_work", size_of::<Work>() as u64, BufferUsages::UNIFORM),
            things: None,
            scratch: None,
            tlas: None,
            version: 0,
            room: 0,
            count: 0,
            land_count: 0,
            copies: 0,
            triangles: 0,
        }
    }
}

const SIZE: AccelerationStructureUpdateMode = AccelerationStructureUpdateMode::Build;

fn shape(
    device: &RenderDevice,
    size: &BlasTriangleGeometrySizeDescriptor,
    label: &'static str,
) -> Blas {
    device.wgpu_device().create_blas(
        &CreateBlasDescriptor {
            label: Some(label),
            flags: AccelerationStructureFlags::PREFER_FAST_TRACE,
            update_mode: SIZE,
        },
        BlasGeometrySizeDescriptors::Triangles {
            descriptors: vec![size.clone()],
        },
    )
}

/// Shapes of meshes that have changed are made again. Has to look before Bevy takes the list of them apart.
pub fn forget(mut scene: ResMut<Scene>, changed: Res<ExtractedAssets<RenderMesh>>) {
    let scene = &mut *scene;
    if scene.land.is_empty() {
        return;
    }
    let gone: HashSet<AssetId<Mesh>> = changed
        .removed
        .iter()
        .chain(changed.modified.iter())
        .copied()
        .collect();
    for id in gone {
        if let Some(shape) = scene.land.remove(&id) {
            scene.old.push((scene.frame, shape));
        }
    }
}

/// Makes the shapes that are missing, and room for all things of this frame.
pub fn prepare(
    mut scene: ResMut<Scene>,
    frame: Res<Frame>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    meshes: Res<RenderAssets<RenderMesh>>,
    allocator: Res<MeshAllocator>,
) {
    let scene = &mut *scene;
    scene.frame += 1;
    let now = scene.frame;
    scene.old.retain(|(since, _)| now - since < LINGERS);
    scene.count = 0;
    if !frame.on() {
        return;
    }
    if scene.solids.is_none()
        && let Some(solids) = &frame.solids
    {
        scene.models(solids, &device, &queue, &buffers);
    }
    if scene.solids.is_none() {
        return;
    }
    let places = scene.pieces(&frame, &device, &queue, &meshes, &allocator);
    scene.land_count = places.len() as u32;
    scene.copies = frame.copies;
    let count = scene.land_count + scene.copies;
    if count == 0 || !scene.reserve(count, &device) {
        return;
    }
    scene.count = count;
    let stretches = &frame.stretches[..frame.stretches.len().min(STRETCHES as usize)];
    let work = Work {
        land: scene.land_count,
        copies: scene.copies,
        stretches: stretches.len() as u32,
        seconds: frame.seconds,
    };
    queue.write_buffer(&scene.work, 0, bytemuck::bytes_of(&work));
    if !stretches.is_empty() {
        queue.write_buffer(&scene.stretches, 0, bytemuck::cast_slice(stretches));
    }
    if let Some(things) = &scene.things
        && !places.is_empty()
    {
        queue.write_buffer(things, 0, bytemuck::cast_slice(&places));
    }
}

impl Scene {
    pub fn ready(&self) -> bool {
        self.count > 0 && self.tlas.is_some()
    }

    /// One shape for each frame of each model.
    fn models(
        &mut self,
        solids: &Arc<Solids>,
        device: &RenderDevice,
        queue: &RenderQueue,
        buffers: &RenderAssets<GpuShaderBuffer>,
    ) {
        let (Some(points), Some(indices)) =
            (buffers.get(&solids.points), buffers.get(&solids.indices))
        else {
            return;
        };
        let mut sizes = Vec::new();
        let mut kinds = Vec::new();
        for solid in &solids.list {
            kinds.push(SolidGpu {
                shapes: sizes.len() as u32,
                vertices: solid.vertices,
                points: solid.points,
                paint: solid.paint,
                first: solid.indices.start,
                kind: solid.flags | if solid.traced { 1 << 31 } else { 0 },
                picture: solid.picture,
                high: solid.high,
            });
            if !solid.traced {
                continue;
            }
            for frame in 0..solid.frames {
                let size = BlasTriangleGeometrySizeDescriptor {
                    vertex_format: VertexFormat::Float32x3,
                    vertex_count: solid.vertices,
                    index_format: Some(IndexFormat::Uint32),
                    index_count: Some(solid.indices.len() as u32),
                    flags: if solid.cutout {
                        AccelerationStructureGeometryFlags::empty()
                    } else {
                        AccelerationStructureGeometryFlags::OPAQUE
                    },
                };
                let first = solid.points + frame * solid.vertices;
                sizes.push((size, first, solid.indices.start));
            }
        }
        self.shapes = sizes.iter().map(|s| shape(device, &s.0, "model")).collect();
        self.triangles = sizes
            .iter()
            .map(|s| s.0.index_count.unwrap_or(0) as usize / 3)
            .sum();
        let mut from = 0;
        while from < sizes.len() {
            let (mut to, mut corners) = (from, 0);
            while to < sizes.len() && (to == from || corners < AT_ONCE) {
                corners += sizes[to].0.index_count.unwrap_or(0) as usize;
                to += 1;
            }
            let entries: Vec<BlasBuildEntry> = (from..to)
                .map(|i| {
                    let (size, first_vertex, first_index) = &sizes[i];
                    BlasBuildEntry {
                        blas: &self.shapes[i],
                        geometry: BlasGeometries::TriangleGeometries(vec![BlasTriangleGeometry {
                            size,
                            vertex_buffer: &points.buffer,
                            first_vertex: *first_vertex,
                            vertex_stride: size_of::<UVec4>() as u64,
                            index_buffer: Some(&indices.buffer),
                            first_index: Some(*first_index),
                            transform_buffer: None,
                            transform_buffer_offset: None,
                        }]),
                    }
                })
                .collect();
            let mut encoder = device.create_command_encoder(&default());
            encoder.build_acceleration_structures(&entries, &[]);
            queue.submit([encoder.finish()]);
            from = to;
        }
        let addresses: Vec<u64> = self
            .shapes
            .iter()
            .map(|s| s.handle().unwrap_or(0))
            .collect();
        let buffer = |label, contents: &[u8]| {
            device.create_buffer_with_data(&BufferInitDescriptor {
                label: Some(label),
                contents,
                usage: BufferUsages::STORAGE,
            })
        };
        self.kinds = Some(buffer("rays_kinds", bytemuck::cast_slice(&kinds)));
        self.addresses = Some(buffer("rays_shapes", bytemuck::cast_slice(&addresses)));
        self.solids = Some(solids.clone());
        self.version += 1;
        info!(
            "rays: {} shapes of {} models, {} triangles",
            self.shapes.len(),
            solids.list.len(),
            self.triangles
        );
    }

    /// The land and all else that is a mesh of its own, and where it lies.
    fn pieces(
        &mut self,
        frame: &Frame,
        device: &RenderDevice,
        queue: &RenderQueue,
        meshes: &RenderAssets<RenderMesh>,
        allocator: &MeshAllocator,
    ) -> Vec<Place> {
        let mut fresh = Vec::new();
        for (id, _) in &frame.land {
            if self.land.contains_key(id) {
                continue;
            }
            let (Some(mesh), Some(vertices), Some(indices)) = (
                meshes.get(*id),
                allocator.mesh_vertex_slice(id),
                allocator.mesh_index_slice(id),
            ) else {
                continue;
            };
            let RenderMeshBufferInfo::Indexed {
                count,
                index_format,
            } = mesh.buffer_info
            else {
                continue;
            };
            let size = BlasTriangleGeometrySizeDescriptor {
                vertex_format: VertexFormat::Float32x3,
                vertex_count: mesh.vertex_count,
                index_format: Some(index_format),
                index_count: Some(count),
                flags: AccelerationStructureGeometryFlags::OPAQUE,
            };
            let stride = mesh.layout.0.layout().array_stride;
            self.land.insert(*id, shape(device, &size, "land"));
            fresh.push((*id, size, stride, vertices, indices));
        }
        if !fresh.is_empty() {
            let entries: Vec<BlasBuildEntry> = fresh
                .iter()
                .map(|(id, size, stride, vertices, indices)| BlasBuildEntry {
                    blas: &self.land[id],
                    geometry: BlasGeometries::TriangleGeometries(vec![BlasTriangleGeometry {
                        size,
                        vertex_buffer: vertices.buffer,
                        first_vertex: vertices.range.start,
                        vertex_stride: *stride,
                        index_buffer: Some(indices.buffer),
                        first_index: Some(indices.range.start),
                        transform_buffer: None,
                        transform_buffer_offset: None,
                    }]),
                })
                .collect();
            let mut encoder = device.create_command_encoder(&default());
            encoder.build_acceleration_structures(&entries, &[]);
            queue.submit([encoder.finish()]);
        }
        let land = frame.land.iter().filter_map(|(id, place)| {
            let shape = self.land.get(id)?.handle()?;
            let m = place.matrix3;
            let t = place.translation;
            let row = |i: usize| [m.x_axis[i], m.y_axis[i], m.z_axis[i], t[i]];
            Some(Place {
                rows: [row(0), row(1), row(2)],
                kind_and_mask: LAND | 0xff << 24,
                flags: 0,
                shape,
            })
        });
        land.collect()
    }

    /// Room for so many things.
    fn reserve(&mut self, count: u32, device: &RenderDevice) -> bool {
        if count <= self.room {
            return true;
        }
        let room = (count + count / 2).max(16_384);
        let things = device.create_buffer(&BufferDescriptor {
            label: Some("rays_things"),
            size: u64::from(room) * build::THING,
            usage: BufferUsages::STORAGE | BufferUsages::TLAS_INPUT | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let Some(scratch) = build::scratch(device, &things, room) else {
            return false;
        };
        let tlas = device.wgpu_device().create_tlas(&CreateTlasDescriptor {
            label: Some("rays"),
            flags: build::FLAGS,
            update_mode: SIZE,
            max_instances: room,
        });
        (self.things, self.scratch, self.tlas) = (Some(things), Some(scratch), Some(tlas));
        self.room = room;
        self.version += 1;
        true
    }

    /// Writes the list of things and builds what rays search. Returns whether there is something to search now.
    pub fn build(
        &mut self,
        copies: &Buffer,
        cache: &PipelineCache,
        ctx: &mut RenderContext,
    ) -> bool {
        let (Some(pipeline), Some(kinds), Some(addresses), Some(things), Some(scratch), Some(tlas)) = (
            cache.get_compute_pipeline(self.place),
            &self.kinds,
            &self.addresses,
            &self.things,
            &self.scratch,
            &mut self.tlas,
        ) else {
            return false;
        };
        let device = ctx.render_device().clone();
        let group = device.create_bind_group(
            "rays_place",
            &cache.get_bind_group_layout(&self.layout),
            &BindGroupEntries::sequential((
                copies.as_entire_binding(),
                self.stretches.as_entire_binding(),
                kinds.as_entire_binding(),
                addresses.as_entire_binding(),
                things.as_entire_binding(),
                self.work.as_entire_binding(),
            )),
        );
        let diagnostics = ctx.diagnostic_recorder();
        let diagnostics = diagnostics.as_deref();
        let encoder = ctx.command_encoder();
        let span = diagnostics.time_span(encoder, "rays_build");
        if self.copies > 0 {
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
                label: Some("rays_place"),
                timestamp_writes: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(self.copies.div_ceil(64), 1, 1);
        }
        let hand_over = |buffer, state| BufferTransition { buffer, state };
        encoder.transition_resources(
            [
                hand_over(
                    &**things,
                    BufferUses::TOP_LEVEL_ACCELERATION_STRUCTURE_INPUT,
                ),
                hand_over(&**scratch, BufferUses::ACCELERATION_STRUCTURE_SCRATCH),
            ]
            .into_iter(),
            std::iter::empty(),
        );
        let mut own = device.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("rays_build"),
        });
        let built = build::build(&mut own, tlas, things, self.count, scratch);
        ctx.add_command_buffer(own.finish());
        span.end(ctx.command_encoder());
        built.is_some()
    }
}

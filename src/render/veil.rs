//! The veil over all places the player's side does not see (`FogOfWarRenderSystem.cs`): never seen is nearly
//! black, seen before is grey. The materials of land, water and buildings read it.

use super::upload::Uploads;
use crate::game::Battle;
use crate::sim::runner::SEEN;
use crate::sim::vision::CELL;
use bevy::asset::RenderAssetUsages;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

/// Brightness of a place that was never seen, was seen once, and is seen now.
const NEVER: u8 = 46;
const ONCE: u8 = 130;
const NOW: u8 = 255;
/// Most cells of a map.
const MOST: i32 = 1024 * 1024;
/// Words in front of the cells: three about the veil, the other 13 about the weather.
const HEAD: usize = 16;

pub type VeiledMaterial = ExtendedMaterial<StandardMaterial, VeilExtension>;

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct VeilExtension {
    #[storage(120, read_only)]
    pub veil: Handle<ShaderBuffer>,
    /// `rays::LIT`.
    #[texture(125)]
    pub lit: Handle<Image>,
}

impl MaterialExtension for VeilExtension {
    fn fragment_shader() -> ShaderRef {
        "shaders/veiled.wesl".into()
    }
}

#[derive(Resource)]
pub struct Veil {
    pub buffer: Handle<ShaderBuffer>,
    head: [u32; HEAD],
    /// What each cell is on its way to, and where it is now.
    goal: Vec<u8>,
    now: Vec<u8>,
    raw: Vec<u8>,
    tick: u32,
    pub first: bool,
}

impl FromWorld for Veil {
    fn from_world(world: &mut World) -> Self {
        let mut buffers = world.resource_mut::<Assets<ShaderBuffer>>();
        // Until the first state arrives there is one bright cell.
        let mut words = vec![0u32; HEAD + MOST as usize / 4];
        words[..3].copy_from_slice(&[1, 1, CELL.to_bits()]);
        words[HEAD] = u32::MAX;
        Self {
            head: std::array::from_fn(|i| words[i]),
            buffer: buffers.add(ShaderBuffer::new(words, RenderAssetUsages::RENDER_WORLD)),
            goal: Vec::new(),
            now: Vec::new(),
            raw: Vec::new(),
            tick: 0,
            first: true,
        }
    }
}

impl Veil {
    /// Tells the shaders about the weather; `air.wesl` names the numbers.
    pub fn weather(&mut self, numbers: &[f32; 13], uploads: &mut Uploads) {
        for (word, number) in self.head[3..].iter_mut().zip(numbers) {
            *word = number.to_bits();
        }
        uploads.write(&self.buffer, [&self.head[..]]);
    }
}

pub fn spread(battle: Res<Battle>, mut veil: ResMut<Veil>, mut uploads: ResMut<Uploads>) {
    let state = &battle.snapshot;
    let fog = &state.fog;
    if fog.size == IVec2::ZERO {
        return;
    }
    // On the largest maps a cell of the veil stands for several.
    let mut coarse = 1;
    while (fog.size / coarse).element_product() > MOST {
        coarse *= 2;
    }
    let size = fog.size / coarse;
    let count = size.element_product() as usize;
    let veil = &mut *veil;
    if veil.tick != state.tick || veil.goal.len() != count {
        veil.tick = state.tick;
        fog.merged(coarse, &mut veil.raw);
        for cell in &mut veil.raw {
            *cell = match *cell {
                c if c & SEEN != 0 => NOW,
                0 => NEVER,
                _ => ONCE,
            };
        }
        soften(&veil.raw, size.x as usize, &mut veil.goal);
    }
    if veil.first {
        veil.now.clone_from(&veil.goal);
    }
    veil.now.resize(count, NEVER);
    if !veil.first && veil.now == veil.goal {
        return;
    }
    veil.first = false;
    for (now, goal) in veil.now.iter_mut().zip(&veil.goal) {
        *now = if *goal > *now {
            now.saturating_add(18).min(*goal)
        } else {
            now.saturating_sub(5).max(*goal)
        };
    }
    veil.head[..3].copy_from_slice(&[
        size.x as u32,
        size.y as u32,
        (CELL * coarse as f32).to_bits(),
    ]);
    // The graphics card takes whole words only.
    let rest = &[0u8; 3][..count.next_multiple_of(4) - count];
    let head: &[u8] = bytemuck::cast_slice(&veil.head);
    uploads.write(&veil.buffer, [head, &veil.now, rest]);
}

/// Mean over each cell and those around it, so that the edge is no staircase.
fn soften(raw: &[u8], width: usize, out: &mut Vec<u8>) {
    let height = raw.len() / width;
    out.clear();
    out.resize(raw.len(), 0);
    for y in 0..height {
        let rows = [y.saturating_sub(1), y, (y + 1).min(height - 1)];
        let [a, b, c] = rows.map(|y| &raw[y * width..(y + 1) * width]);
        let column = |x: usize| u32::from(a[x]) + 2 * u32::from(b[x]) + u32::from(c[x]);
        for x in 0..width {
            let sum = column(x.saturating_sub(1)) + 2 * column(x) + column((x + 1).min(width - 1));
            out[y * width + x] = (sum / 16) as u8;
        }
    }
}

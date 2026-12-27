// Things of Bevy's own material under the veil: water, roads and trees.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
};
import super::air::{full_size, seen, weathered};
import super::lit::lit_at;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.frag_coord = full_size(in.position);
    let color = alpha_discard(
        pbr_input.material.flags, pbr_input.material.alpha_cutoff, pbr_input.material.base_color);
    pbr_input.material.base_color = vec4(weathered(color.rgb, pbr_input.N.y, 0.9), color.a);
    let lit = lit_at(in.position, in.world_position.xyz, pbr_input.world_normal);
    pbr_input.directional_shadow_factor = lit.sun;
    pbr_input.diffuse_occlusion *= lit.sky;
    pbr_input.specular_occlusion *= lit.sky;
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    out.color = vec4(seen(out.color.rgb, in.world_position.xyz), out.color.a);
    return out;
}

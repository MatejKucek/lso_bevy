"""Builds the rocket, the stages it falls into, and the satellites, each with two coarser levels.

    C:/Dev/blender51/blender.exe -b --factory-startup --python-exit-code 1 --python tools/space_models.py -- \
        [--only Name,Name] [--preview folder sheet.png]

Writes assets/models/{SpaceRocket,SpaceCore,SpaceBooster,SpaceStage,SpaceUpper,SpaceCarrier,SpaceFairing,Satellite,
Icarus,OrbitalMissilePlatform,Hunter}[_lod1|_lod2].glb. Their pictures come from tools/space_trim.py. They replace the
plainer models of the C# version; `import_assets.sh` leaves them alone.

Blender's axes: Z up, metres, the rocket stands on its engines at the origin. A satellite looks down, its wings lie
along X and it flies towards +X in the game. Wings have the part code 8: `mass.wesl` folds them up.
"""
import math
import os
import sys

import bmesh
import bpy
from mathutils import Matrix, Vector

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import space_trim as trim

sys.path.insert(0, os.path.join(trim.FLOW, "projects", "blender"))
import polish_lib as pl

OUT = os.path.normpath(os.path.join(HERE, "..", "assets", "models"))
TAU = math.tau
WING = 8
X, Y, Z = Vector((1, 0, 0)), Vector((0, 1, 0)), Vector((0, 0, 1))
# Metres that go into the whole width of the sheet, and into the height of a strip.
WIDE = {"hull": 16.0, "foil": 8.0, "solar": 12.8, "bell": 4.0, "ribs": 8.0, "graphite": 8.0, "radiator": 8.0,
        "team": 8.0, "check": 8.0, "steel": 8.0}
HIGH = {"hull": 4.0, "foil": 1.0, "solar": 1.6, "bell": 1.0, "ribs": 0.8, "graphite": 1.0, "radiator": 1.0, "team": 1.0,
        "check": 1.0, "steel": 0.5}


class Kit:
    """One level of one model. `lod` is the coarsest level a part is still in: 0 only close up, 2 always."""

    def __init__(self, lod):
        self.lod = lod
        self.verts, self.index, self.faces = [], {}, []
        self.group = 0
        self.M = Matrix.Identity(4)
        self.part = (0, (0.0, 0.0), 0.0)
        self.shift = 0.0

    def on(self, lod):
        return self.lod <= lod

    def at(self, m):
        """The same kit with other coordinates: `with k.at(matrix):`."""
        kit = self

        class At:
            def __enter__(self):
                self.old, kit.M = kit.M, kit.M @ m

            def __exit__(self, *_):
                kit.M = self.old
        return At()

    def wing(self, root, width):
        kit = self

        class Wing:
            def __enter__(self):
                kit.part = (WING, root, width)

            def __exit__(self, *_):
                kit.part = (0, (0.0, 0.0), 0.0)
        return Wing()

    def face(self, points, uvs, tile):
        """`uvs` are shares: of the sheet's width, which may go on beyond 1, and of the strip's height."""
        first, high = trim.LAYOUT[tile]
        ids = []
        for p in points:
            p = self.M @ Vector(p)
            key = (self.group, round(p.x, 4), round(p.y, 4), round(p.z, 4))
            if key not in self.index:
                self.index[key] = len(self.verts)
                self.verts.append(p)
            ids.append(self.index[key])
        inset = 2.0
        uvs = [(u, 1 - (first + inset + min(max(v, 0), 1) * (high - 2 * inset)) / trim.SIZE) for u, v in uvs]
        keep = [i for i in range(len(ids)) if ids[i] != ids[i - 1]]
        if len({ids[i] for i in keep}) < 3:
            return
        self.faces.append(([ids[i] for i in keep], [uvs[i] for i in keep], self.part))

    def quad(self, points, tile, turned=False):
        """Four corners, counter-clockwise from outside. The picture keeps its scale; U runs along the first edge."""
        a, b, _, d = (Vector(p) for p in points)
        wide, high = (b - a).length, (d - a).length
        self.shift = (self.shift + 0.137) % 1.0
        s = 0.0 if tile == "solar" else self.shift
        if turned:
            u, v = high / WIDE[tile], min(wide / HIGH[tile], 1)
            uvs = [(s, 0), (s, v), (s + u, v), (s + u, 0)]
        else:
            u, v = wide / WIDE[tile], min(high / HIGH[tile], 1)
            uvs = [(s, 0), (s + u, 0), (s + u, v), (s, v)]
        self.group += 1
        self.face(points, uvs, tile)

    def decal(self, points, name):
        """A picture of the last strip, upright: its lower left corner is the first point."""
        a, w = trim.DECALS[name]
        a, b = (a + 1) / trim.SIZE, (a + w - 1) / trim.SIZE
        self.group += 1
        self.face(points, [(a, 1), (b, 1), (b, 0), (a, 0)], "decal")

    def box(self, lo, hi, tile, lod=1, top=None, under=None, skip=""):
        if not self.on(lod):
            return
        (x, y, z), (a, b, c) = lo, hi
        sides = {"d": [(x, b, z), (a, b, z), (a, y, z), (x, y, z)], "u": [(x, y, c), (a, y, c), (a, b, c), (x, b, c)],
                 "f": [(x, y, z), (a, y, z), (a, y, c), (x, y, c)], "b": [(a, b, z), (x, b, z), (x, b, c), (a, b, c)],
                 "r": [(a, y, z), (a, b, z), (a, b, c), (a, y, c)], "l": [(x, b, z), (x, y, z), (x, y, c), (x, b, c)]}
        for name, points in sides.items():
            if name in skip:
                continue
            one = {"u": top, "d": under}.get(name) or tile
            p = [Vector(q) for q in points]
            self.quad(points, one, turned=(p[1] - p[0]).length < (p[3] - p[0]).length)

    def lathe(self, center, profile, tile, seg=24, lod=2, across=False, turns=None, arc=(0.0, 1.0), smooth=True, flip=False):
        """`profile`: height and radius from bottom to top. `across` lets U run around instead of up."""
        if not self.on(lod):
            return
        seg = max(5, round(seg * (1, 0.6, 0.36)[self.lod]))
        cx, cy = center
        a0, a1 = arc
        self.group += 1
        lengths = [0.0]
        for (z0, r0), (z1, r1) in zip(profile, profile[1:]):
            lengths.append(lengths[-1] + math.hypot(z1 - z0, r1 - r0))
        full = max(r for _, r in profile) * TAU
        turns = turns or max(1, round(full / WIDE[tile] * 4) / 4)
        self.shift = (self.shift + 0.171) % 1.0
        for k in range(len(profile) - 1):
            if not smooth:
                self.group += 1
            for i in range(seg):
                s0, s1 = a0 + (a1 - a0) * i / seg, a0 + (a1 - a0) * (i + 1) / seg
                points, uvs = [], []
                for s, j in ((s0, k), (s1, k), (s1, k + 1), (s0, k + 1)):
                    z, r = profile[j]
                    points.append((cx + r * math.cos(TAU * s), cy + r * math.sin(TAU * s), z))
                    if across:
                        uvs.append((s * turns, lengths[j] / lengths[-1]))
                    else:
                        uvs.append((self.shift + lengths[j] / WIDE[tile], s))
                if flip:
                    points.reverse()
                    uvs.reverse()
                self.face(points, uvs, tile)

    def disc(self, center, z, r, tile, seg=24, lod=2, up=True, picture=None, inner=0.0):
        if not self.on(lod):
            return
        seg = max(5, round(seg * (1, 0.6, 0.36)[self.lod]))
        cx, cy = center
        self.group += 1
        first, wide = trim.DECALS[picture] if picture else (0, 0)
        for i in range(seg):
            a, b = TAU * i / seg, TAU * (i + 1) / seg
            ring = [(a, inner), (a, r), (b, r), (b, inner)]
            if not up:
                ring.reverse()
            points = [(cx + q * math.cos(s), cy + q * math.sin(s), z) for s, q in ring]
            if picture:
                uvs = [((first + wide * (0.5 + 0.49 * q / r * math.cos(s))) / trim.SIZE, 0.5 + 0.49 * q / r * math.sin(s)) for s, q in ring]
                self.face(points, uvs, "decal")
            else:
                uvs = [(0.3 + q * math.cos(s) / WIDE[tile], 0.5 + 0.45 * q / r * math.sin(s)) for s, q in ring]
                self.face(points, uvs, tile)

    def tube(self, p, q, r, tile="steel", seg=8, lod=1, r1=None, caps=True):
        """A round bar between two points."""
        if not self.on(lod):
            return
        p, q = Vector(p), Vector(q)
        way = q - p
        turn = way.to_track_quat("Z", "Y").to_matrix().to_4x4()
        with self.at(Matrix.Translation(p) @ turn):
            high = way.length
            self.lathe((0, 0), [(0, r), (high, r if r1 is None else r1)], tile, seg / (1, 0.6, 0.36)[self.lod], lod=2)
            if caps:
                self.disc((0, 0), high, r if r1 is None else r1, tile, seg / (1, 0.6, 0.36)[self.lod])
                self.disc((0, 0), 0, r, tile, seg / (1, 0.6, 0.36)[self.lod], up=False)

    def bell(self, center, z, r, high, throat=0.34, lod=2, seg=20):
        """The bell of an engine, open below, with its black inside."""
        cx, cy = center
        curve = [(0, 1), (0.18, 0.93), (0.42, 0.78), (0.70, 0.56), (1, throat)]
        self.lathe(center, [(z + high * a, r * b) for a, b in curve], "bell", seg, lod, across=True, turns=1)
        first, wide = trim.DECALS["black"]
        self.group += 1
        n = max(5, round(seg * (1, 0.6, 0.36)[self.lod]))
        u = (first + wide * 0.5) / trim.SIZE
        if self.on(lod):
            for i in range(n):
                a, b = TAU * i / n, TAU * (i + 1) / n
                rim = lambda s, h, q: (cx + q * math.cos(s), cy + q * math.sin(s), z + h)
                self.face([rim(b, 0, r * 0.97), rim(a, 0, r * 0.97), rim(a, high * 0.75, r * 0.4), rim(b, high * 0.75, r * 0.4)], [(u, 0.5)] * 4, "decal")
                self.face([rim(b, high * 0.75, r * 0.4), rim(a, high * 0.75, r * 0.4), (cx, cy, z + high * 0.8)], [(u, 0.5)] * 3, "decal")

    def mesh(self, name):
        me = bpy.data.meshes.new(name)
        me.from_pydata(self.verts, [], [f[0] for f in self.faces])
        layers = [me.uv_layers.new(name=n, do_init=False) for n in (pl.UV_TEX, pl.UV_AO, pl.UV_PIVOT, pl.UV_PART)]
        at = 0
        for ids, uvs, (code, root, width) in self.faces:
            for i, uv in enumerate(uvs):
                layers[0].data[at + i].uv = uv
                layers[1].data[at + i].uv = (1.0, 0.5)
                layers[2].data[at + i].uv = (root[0], 1 - root[1])
                layers[3].data[at + i].uv = (code / 16, 1 - (width / 16 + 0.5))
            at += len(ids)
        ob = bpy.data.objects.new(name, me)
        bpy.context.scene.collection.objects.link(ob)
        bm = bmesh.new()
        bm.from_mesh(me)
        bmesh.ops.triangulate(bm, faces=bm.faces)
        bm.to_mesh(me)
        bm.free()
        me.materials.append(material())
        pl.shade(ob, 38)
        pl.paint(ob)
        return ob


SHEET = [None]


def material():
    mat = bpy.data.materials.get("tex_SpaceTrim")
    if mat:
        return mat
    mat = bpy.data.materials.new("tex_SpaceTrim")
    mat.use_nodes = True
    if SHEET[0]:
        tree = mat.node_tree
        node = tree.nodes.new("ShaderNodeTexImage")
        node.image = bpy.data.images.load(SHEET[0])
        tree.links.new(node.outputs[0], tree.nodes["Principled BSDF"].inputs["Base Color"])
        tree.nodes["Principled BSDF"].inputs["Roughness"].default_value = 0.4
    return mat


# ------------------------------------------------------------------------------------------------------------- rocket
def first_stage(k, open_top=False):
    k.bell((0, 0), 0.0, 0.62, 1.35)
    for i in range(4 if k.on(1) else 0):
        a = TAU * (i + 0.5) / 4
        k.bell((0.92 * math.cos(a), 0.92 * math.sin(a)), 0.05, 0.40, 1.0, lod=1, seg=14)
    k.disc((0, 0), 1.2, 1.42, "graphite", 28, up=False)
    k.lathe((0, 0), [(1.2, 1.42), (1.5, 1.56), (2.9, 1.56), (3.1, 1.5)], "graphite", 28)
    k.lathe((0, 0), [(3.1, 1.5), (8.1, 1.5), (13.1, 1.5), (15.3, 1.5)], "hull", 28)
    for z in (3.1, 6.5, 9.95, 13.2):
        k.lathe((0, 0), [(z, 1.5), (z + 0.03, 1.545), (z + 0.17, 1.545), (z + 0.2, 1.5)], "steel", 28, 0, across=True)
    k.lathe((0, 0), [(15.3, 1.503), (16.3, 1.503)], "check", 28, across=True, turns=0.5)
    k.lathe((0, 0), [(16.3, 1.5), (17.2, 1.5)], "team", 28, across=True)
    k.lathe((0, 0), [(17.2, 1.5), (17.25, 1.55), (17.4, 1.55), (17.45, 1.5)], "steel", 28, 1, across=True)
    k.lathe((0, 0), [(17.2 if k.lod == 2 else 17.45, 1.5), (18.65, 1.5)], "ribs", 28)
    if open_top:
        k.lathe((0, 0), [(17.3, 1.42), (18.65, 1.42)], "graphite", 28, flip=True)
        k.disc((0, 0), 18.65, 1.5, "steel", 28, inner=1.42)
        k.disc((0, 0), 17.3, 1.42, "graphite", 28)
    # Cable ducts, feed line, and small fins between the boosters.
    for a in (0.20, 0.31, 0.70, 0.81):
        with k.at(Matrix.Rotation(TAU * a, 4, "Z")):
            k.box((1.46, -0.09, 3.3), (1.62, 0.09, 15.1), "hull", 0 if a in (0.20, 0.70) else 1, skip="l")
            for z in (4.6, 7.4, 10.6, 13.7):
                k.box((1.48, -0.14, z), (1.66, 0.14, z + 0.18), "steel", 0, skip="l")
    for s in (-1, 1):
        with k.at(Matrix.Rotation(TAU * s / 4, 4, "Z")):
            for side in (-1, 1):
                points = [(1.5, side * 0.05, 1.5), (2.42, side * 0.05, 1.15), (2.42, side * 0.05, 2.0), (1.5, side * 0.05, 4.1)]
                k.quad(points if side < 0 else points[::-1], "graphite", turned=True)
            k.quad([(1.5, 0.05, 1.5), (1.5, -0.05, 1.5), (2.42, -0.05, 1.15), (2.42, 0.05, 1.15)][::-1], "steel")
            k.quad([(2.42, -0.05, 1.15), (2.42, 0.05, 1.15), (2.42, 0.05, 2.0), (2.42, -0.05, 2.0)], "steel")
            k.quad([(2.42, -0.05, 2.0), (2.42, 0.05, 2.0), (1.5, 0.05, 4.1), (1.5, -0.05, 4.1)], "steel")
    # The name down the side.
    for a in (0.0, 0.5):
        with k.at(Matrix.Rotation(TAU * (a - 0.25), 4, "Z")):
            letters(k, 1.512, 0.62, 8.4, 13.0, "name")


def letters(k, r, half, low, high, name, lod=1):
    """A picture on a round wall that faces +X, read from top to bottom."""
    if not k.on(lod):
        return
    first, wide = trim.DECALS[name]
    n = 6 if k.lod == 0 else 3
    turn = half / r
    k.group += 1
    for i in range(n):
        s0, s1 = i / n, (i + 1) / n
        points = [(r * math.cos(turn * (2 * s - 1)), r * math.sin(turn * (2 * s - 1)), z) for s, z in ((s0, low), (s1, low), (s1, high), (s0, high))]
        u = lambda z: (first + 2 + (wide - 4) * (high - z) / (high - low)) / trim.SIZE
        k.face(points, [(u(low), 1 - s0), (u(low), 1 - s1), (u(high), 1 - s1), (u(high), 1 - s0)], "decal")


FAIRING = [(25.35, 1.84), (28.3, 1.84), (29.2, 1.78), (30.1, 1.60), (30.9, 1.34), (31.6, 1.02), (32.2, 0.64), (32.6, 0.32), (32.8, 0.03)]


def second_stage(k, engine=True):
    if engine:
        k.bell((0, 0), 17.2, 0.72, 1.5)
        k.disc((0, 0), 18.65, 1.49, "graphite", 28, up=False)
        for i in range(4 if k.on(0) else 0):
            a = TAU * i / 4
            k.tube((0.35 * math.cos(a), 0.35 * math.sin(a), 18.2), (1.1 * math.cos(a), 1.1 * math.sin(a), 18.66), 0.05, lod=0)
    k.lathe((0, 0), [(18.65, 1.5), (22.6, 1.5)], "hull", 28)
    k.lathe((0, 0), [(18.65, 1.5), (18.68, 1.55), (18.82, 1.55), (18.85, 1.5)], "steel", 28, 1, across=True)
    k.lathe((0, 0), [(22.6, 1.5), (23.7, 1.5)], "team", 28, across=True)
    k.lathe((0, 0), [(23.7, 1.5), (24.4, 1.5), (25.15, 1.82), (25.35, 1.82)], "ribs", 28)
    for i in range(4 if k.on(0) else 0):
        with k.at(Matrix.Rotation(TAU * (i + 0.5) / 4, 4, "Z")):
            k.box((1.44, -0.22, 20.1), (1.68, 0.22, 20.8), "graphite", 0, skip="l")
            for z in (20.15, 20.6):
                k.tube((1.66, 0, z + 0.07), (1.8, 0, z + 0.07), 0.06, "steel", 6, 0, r1=0.09)
    with k.at(Matrix.Rotation(-TAU * 0.25, 4, "Z")):
        letters(k, 1.512, 0.46, 19.4, 21.9, "number")


def fairing(k, arc=(0.0, 1.0), inside=False):
    seg = 32 * (arc[1] - arc[0])
    k.lathe((0, 0), FAIRING, "hull", seg, arc=arc)
    k.lathe((0, 0), [(26.6, 1.852), (27.15, 1.852)], "team", seg, 1, across=True, turns=1, arc=arc)
    k.lathe((0, 0), [(25.35, 1.84), (25.37, 1.89), (25.5, 1.89), (25.52, 1.84)], "steel", seg, 1, across=True, arc=arc)
    if inside:
        k.lathe((0, 0), [(z, r * 0.96) for z, r in FAIRING], "ribs", seg, arc=arc, flip=True)
        for s, side in ((arc[0], 1), (arc[1], -1)):
            c, d = math.cos(TAU * s), math.sin(TAU * s)
            for (z0, r0), (z1, r1) in zip(FAIRING, FAIRING[1:]):
                points = [(r0 * 0.96 * c, r0 * 0.96 * d, z0), (r0 * c, r0 * d, z0), (r1 * c, r1 * d, z1), (r1 * 0.96 * c, r1 * 0.96 * d, z1)]
                k.quad(points if side > 0 else points[::-1], "steel")
    else:
        # The seam along which it opens.
        for a in (0.0, 0.5):
            with k.at(Matrix.Rotation(TAU * a, 4, "Z")):
                k.box((1.80, -0.05, 25.5), (1.875, 0.05, 28.4), "graphite", 0, skip="l")
        with k.at(Matrix.Rotation(-TAU * 0.25, 4, "Z")):
            if k.on(0):
                k.decal([(1.86, -0.45, 27.5), (1.86, 0.45, 27.5), (1.86, 0.45, 28.0), (1.86, -0.45, 28.0)], "label")


def booster(k, x=0.0, low=0.0):
    """Solid booster whose outer side is +X."""
    k.bell((x, 0), low + 0.35, 0.50, 0.85, seg=16)
    k.disc((x, 0), low + 1.1, 0.56, "graphite", 18, up=False)
    k.lathe((x, 0), [(low + 1.1, 0.56), (low + 1.35, 0.74), (low + 2.0, 0.74), (low + 2.2, 0.68)], "graphite", 18)
    k.lathe((x, 0), [(low + 2.2, 0.68), (low + 14.2, 0.68)], "hull", 18)
    for z in (2.2, 5.2, 8.2, 11.2, 14.05):
        k.lathe((x, 0), [(low + z, 0.68), (low + z + 0.03, 0.72), (low + z + 0.17, 0.72), (low + z + 0.2, 0.68)], "steel", 18, 0 if z not in (2.2, 14.05) else 1, across=True)
    k.lathe((x, 0), [(low + 14.2, 0.68), (low + 15.2, 0.68)], "team", 18, across=True)
    k.lathe((x, 0), [(low + 15.2, 0.68), (low + 15.9, 0.63), (low + 16.6, 0.48), (low + 17.2, 0.27), (low + 17.5, 0.1), (low + 17.6, 0.01)], "hull", 18)
    k.box((x + 0.62, -0.07, low + 2.4), (x + 0.76, 0.07, low + 14.0), "graphite", 0, skip="l")
    with k.at(Matrix.Translation((x, 0, 0))):
        k.box((0.62, -0.055, low + 1.3), (1.28, 0.055, low + 2.3), "graphite", 1, skip="lu")
        for s in (-1, 1):
            tip = [(0.62, s * 0.055, low + 2.3), (1.28, s * 0.055, low + 2.3), (0.62, s * 0.055, low + 4.4)]
            if k.on(1):
                k.group += 1
                k.face(tip if s < 0 else tip[::-1], [(0, 0), (0.08, 0), (0, 1)], "graphite")
        if k.on(1):
            k.quad([(1.28, -0.055, low + 2.3), (1.28, 0.055, low + 2.3), (0.62, 0.055, low + 4.4), (0.62, -0.055, low + 4.4)], "steel")


def boosters(k):
    for s in (0, 1):
        with k.at(Matrix.Rotation(TAU * s / 2, 4, "Z")):
            booster(k, 2.22)
            for z in (2.9, 13.7):
                k.tube((1.45, 0, z), (1.6, 0, z), 0.26, lod=1)
                for y in (-0.35, 0.35):
                    k.tube((1.42, y, z + 0.5), (1.65, y * 0.6, z + 0.15), 0.06, lod=0, seg=6)


# --------------------------------------------------------------------------------------------------------- satellites
def wings(k, root, width, count, y0, y1, gap=0.09, yoke=1.0, thick=0.07):
    """Both wings of one row; the yoke reaches from `yoke` to the first hinge."""
    middle = (y0 + y1) / 2
    for s in (-1, 1):
        with k.wing((s * root, 0.0), width):
            for i in range(count):
                a, b = root + i * width + gap / 2, root + (i + 1) * width - gap / 2
                lo, hi = sorted((s * a, s * b))
                rows = max(1, round((y1 - y0) / HIGH["solar"] / 1.1))
                for face in (1, -1):
                    z = face * thick * 0.5
                    for r in range(rows):
                        c, d = y0 + (y1 - y0) * r / rows, y0 + (y1 - y0) * (r + 1) / rows
                        points = [(lo, c, z), (hi, c, z), (hi, d, z), (lo, d, z)]
                        points = points if face > 0 else [points[1], points[0], points[3], points[2]]
                        k.group += 1
                        cells = max(2, round((hi - lo) / 0.4)) / 32
                        k.face(points, [(0, 0.004), (cells, 0.004), (cells, 0.996), (0, 0.996)], "solar")
                if k.on(1):
                    edge = 0.06 if k.lod == 0 else 0.09
                    for y in (y0 - edge, y1):
                        k.box((lo, y, -thick), (hi, y + edge, thick), "steel")
                    for x in (lo, hi - edge):
                        k.box((x, y0, -thick), (x + edge, y1, thick), "steel", 0)
                if i + 1 < count:
                    x = s * (root + (i + 1) * width)
                    for y in (y0 + (y1 - y0) * 0.2, y0 + (y1 - y0) * 0.8):
                        k.box((x - gap, y - 0.08, -thick * 1.2), (x + gap, y + 0.08, thick * 1.2), "foil", 0)
        # Drive and yoke do not fold.
        end = root + 0.05
        k.tube((s * yoke, middle, 0), (s * (yoke + (end - yoke) * 0.45), middle, 0), 0.13, "graphite", 10, 2)
        for y in (y0 + (y1 - y0) * 0.22, y1 - (y1 - y0) * 0.22):
            k.tube((s * (yoke + (end - yoke) * 0.4), middle, 0), (s * end, y, 0), 0.055, "steel", 6, 1)
        k.tube((s * end, y0 + (y1 - y0) * 0.15, 0), (s * end, y1 - (y1 - y0) * 0.15, 0), 0.06, "steel", 6, 1)


def dish(k, center, r, way, lod=2):
    """An antenna that looks along `way`."""
    turn = Vector(way).to_track_quat("Z", "Y").to_matrix().to_4x4()
    with k.at(Matrix.Translation(center) @ turn):
        bowl = [(0.0, 0.08 * r), (0.05 * r, 0.35 * r), (0.17 * r, 0.7 * r), (0.34 * r, r)]
        k.lathe((0, 0), bowl, "hull", 24, lod, flip=True)
        k.lathe((0, 0), [(z - 0.05 * r, q) for z, q in bowl], "graphite", 24, lod)
        k.lathe((0, 0), [(0.29 * r, r), (0.34 * r, r * 1.03), (0.36 * r, r)], "steel", 24, 0, across=True)
        for i in range(3):
            a = TAU * i / 3
            k.tube((0.85 * r * math.cos(a), 0.85 * r * math.sin(a), 0.27 * r), (0, 0, 0.95 * r), 0.018 + 0.006 * r, "steel", 5, 0)
        k.tube((0, 0, 0.85 * r), (0, 0, 1.08 * r), 0.09 * r, "foil", 8, 1)
        k.tube((0, 0, -0.05 * r), (0, 0, -0.45 * r), 0.1 * r, "graphite", 8, 1)


def thruster(k, p, way, r=0.14):
    turn = (-Vector(way)).to_track_quat("Z", "Y").to_matrix().to_4x4()
    with k.at(Matrix.Translation(p) @ turn):
        k.bell((0, 0), -r * 2, r, r * 2, lod=0, seg=12)


def whip(k, p, high, cross=0.5):
    x, y, z = p
    k.tube(p, (x, y, z + high), 0.028, "steel", 5, 1)
    for s in (0.72, 0.9):
        k.tube((x - cross * s, y, z + high * s), (x + cross * s, y, z + high * s), 0.018, "steel", 4, 0)


def recon(k):
    """A telescope that looks down, with a bus around its upper half."""
    k.box((-1.0, -0.85, -0.55), (1.0, 0.85, 1.0), "foil", 2, top="radiator")
    for x in (-1.04, 0.96):
        for y in (-0.89, 0.81):
            k.box((x, y, -0.6), (x + 0.08, y + 0.08, 1.05), "steel", 0)
    for z in (-0.6, 0.97):
        for y in (-0.89, 0.81):
            k.box((-1.04, y, z), (1.04, y + 0.08, z + 0.08), "steel", 0)
    k.box((-0.72, -0.62, 1.0), (0.72, 0.62, 1.08), "team", 2)
    k.box((-0.5, 0.86, -0.35), (0.5, 0.93, 0.75), "team", 1, skip="f")
    k.box((-0.62, -0.95, -0.4), (0.62, -0.85, 0.8), "radiator", 1, skip="b")
    # Telescope with its baffle, open cover and dark glass.
    k.lathe((0, 0), [(-1.62, 0.66), (-0.55, 0.66)], "graphite", 26)
    for z in (-0.85, -1.2):
        k.lathe((0, 0), [(z, 0.66), (z + 0.02, 0.70), (z + 0.1, 0.70), (z + 0.12, 0.66)], "steel", 26, 0, across=True)
    k.lathe((0, 0), [(-1.66, 0.60), (-1.68, 0.64), (-1.66, 0.69), (-1.56, 0.69)], "steel", 26, 1, across=True)
    k.lathe((0, 0), [(-1.66, 0.60), (-1.3, 0.58)], "ribs", 26, 1, flip=True)
    k.disc((0, 0), -1.34 if k.on(1) else -1.62, 0.6, "graphite", 26, up=False, picture="glass")
    with k.at(Matrix.Translation((0.66, 0, -1.62)) @ Matrix.Rotation(math.radians(-118), 4, "Y")):
        k.lathe((0.66, 0), [(-0.03, 0.66), (0.03, 0.66)], "steel", 26, 1, across=True)
        k.disc((0.66, 0), 0.03, 0.66, "foil", 26, 1)
        k.disc((0.66, 0), -0.03, 0.66, "graphite", 26, 1, up=False)
    for x, y in ((-0.72, -0.5), (0.72, -0.5)):
        k.tube((x, y, -0.55), (x * 1.05, y * 1.2, -1.0), 0.13, "graphite", 10, 0)
        k.disc((x * 1.05, y * 1.2), -1.001, 0.12, "graphite", 10, 0, up=False, picture="glass")
    dish(k, (-0.15, -0.1, 1.72), 0.92, (0.25, -0.55, 0.8))
    k.tube((-0.15, 0, 1.05), (-0.15, -0.02, 1.5), 0.1, "graphite", 8, 1)
    whip(k, (0.78, 0.62, 1.05), 1.55)
    for x in (-0.8, 0.8):
        for y in (-0.65, 0.65):
            thruster(k, (x, y, -0.62), (0, 0, -1))
    wings(k, 2.0, 1.63, 3, -1.24, 1.24)


def laser(k):
    """An eight-sided bus with four stores of energy around one large barrel."""
    k.lathe((0, 0), [(-0.85, 2.6), (-0.6, 3.1), (0.75, 3.1), (1.0, 2.7)], "graphite", 8 / (1, 0.6, 0.36)[k.lod], smooth=False)
    k.disc((0, 0), 1.0, 2.7, "radiator", 8 / (1, 0.6, 0.36)[k.lod])
    k.disc((0, 0), -0.85, 2.6, "graphite", 8 / (1, 0.6, 0.36)[k.lod], up=False)
    k.lathe((0, 0), [(1.0, 1.9), (1.3, 1.75), (1.42, 1.5)], "foil", 24)
    k.disc((0, 0), 1.42, 1.5, "team", 24)
    k.lathe((0, 0), [(1.40, 1.05), (1.58, 1.0), (1.66, 0.8)], "ribs", 20, 1)
    k.disc((0, 0), 1.66, 0.8, "radiator", 20, 1)
    for i in range(4):
        with k.at(Matrix.Rotation(TAU * (i + 0.5) / 4, 4, "Z")):
            # Stores lie across the corners.
            k.box((1.95, -0.75, -1.35), (3.05, 0.75, 0.72), "foil", 2)
            for y in (-0.55, 0.0, 0.55):
                k.box((1.9, y - 0.06, -1.4), (3.1, y + 0.06, 0.78), "steel", 0)
            k.tube((2.4, 0, -1.35), (1.1, 0, -1.9), 0.13, "bell", 8, 0)
            thruster(k, (2.7, 0.45, -1.4), (0, 0, -1), 0.2)
            thruster(k, (2.7, -0.45, -1.4), (0, 0, -1), 0.2)
    for s in (-1, 1):
        k.box((-0.85, s * 2.92 - 0.06, -0.5), (0.85, s * 2.92 + 0.06, 0.55), "team", 1)
        # Fins for the heat.
        for x in (-1.35, 1.35):
            y0, y1 = sorted((s * 3.3, s * 5.6))
            k.box((x - 1.05, y0, 0.45), (x + 1.05, y1, 0.6), "radiator", 2)
            for q in (y0, y1 - 0.08):
                k.box((x - 1.1, q, 0.40), (x + 1.1, q + 0.08, 0.65), "steel", 0)
            k.tube((x, s * 2.6, 0.5), (x, s * 3.4, 0.5), 0.13, "bell", 8, 1)
    # The barrel.
    k.lathe((0, 0), [(-1.5, 1.95), (-0.85, 1.95)], "ribs", 28)
    k.disc((0, 0), -1.5, 1.95, "graphite", 28, up=False)
    k.lathe((0, 0), [(-1.8, 1.55), (-1.5, 1.6)], "team", 28, across=True)
    k.lathe((0, 0), [(-3.15, 1.1), (-2.8, 1.26), (-1.8, 1.26)], "graphite", 28)
    for z in (-2.05, -2.35, -2.65):
        k.lathe((0, 0), [(z, 1.26), (z + 0.03, 1.40), (z + 0.12, 1.40), (z + 0.15, 1.26)], "steel", 28, 1, across=True)
    for i in range(8 if k.on(0) else 0):
        a = TAU * i / 8
        k.tube((1.42 * math.cos(a), 1.42 * math.sin(a), -2.85), (1.42 * math.cos(a), 1.42 * math.sin(a), -1.7), 0.09, "bell", 6, 0)
    k.lathe((0, 0), [(-3.86, 1.06), (-3.80, 1.2), (-3.2, 1.2), (-3.12, 1.1)], "hull", 28)
    k.lathe((0, 0), [(-3.86, 1.06), (-3.4, 0.86)], "ribs", 28, 1, flip=True)
    k.disc((0, 0), -3.42 if k.on(1) else -3.86, 0.9 if k.on(1) else 1.06, "graphite", 28, up=False, picture="lens")
    dish(k, (1.7, -1.4, 1.75), 0.75, (0.5, -0.4, 0.8), 1)
    whip(k, (-1.7, 1.5, 1.0), 1.9, 0.6)
    for y in (-2.65, 2.65):
        wings(k, 4.1, 3.55, 2, y - 1.95, y + 1.95, 0.14, yoke=2.4, thick=0.1)


def warhead(k, x, y, number):
    k.lathe((x, y), [(-7.10, 0.02), (-6.8, 0.2), (-6.3, 0.42), (-5.7, 0.6), (-5.3, 0.68)], "graphite", 16)
    k.lathe((x, y), [(-5.3, 0.68), (-4.3, 0.68)], "team", 16, across=True)
    k.lathe((x, y), [(-4.3, 0.68), (-1.0, 0.68), (-0.7, 0.55)], "hull", 16)
    k.lathe((x, y), [(-2.1, 0.688), (-1.6, 0.688)], "check", 16, 0, across=True, turns=0.25)
    k.lathe((x, y), [(-0.7, 0.4), (-0.25, 0.48)], "bell", 14, 1, across=True, turns=0.5)
    for i in range(4 if k.on(1) else 0):
        with k.at(Matrix.Translation((x, y, 0)) @ Matrix.Rotation(TAU * (i + 0.5) / 4, 4, "Z")):
            k.box((0.62, -0.04, -2.0), (1.02, 0.04, -0.8), "graphite", 1, skip="l")
    for z in (-2.75, -4.05):
        k.lathe((x, y), [(z, 0.72), (z, 0.84), (z + 0.28, 0.84), (z + 0.28, 0.72)], "foil", 16, 0, across=True, smooth=False)


def platform(k):
    """A long spine between two racks of four missiles that hang down."""
    k.box((-2.0, -7.2, -1.3), (2.0, 7.2, 1.2), "graphite", 2)
    for i, y in enumerate((-6.9, -3.42, 0.06, 3.54)):
        k.box((-2.08, y, -1.05), (2.08, y + 3.3, 0.95), "hull", 1 if k.lod < 2 else 2, skip="ud")
        k.box((-1.7, y + 0.1, 1.2), (1.7, y + 3.2, 1.36), "foil" if i % 2 else "radiator", 2, skip="d")
        k.box((-1.5, y + 0.15, -1.46), (1.5, y + 3.15, -1.3), "foil", 1, skip="u")
        k.box((-0.55, y + 0.5, 1.36), (0.55, y + 2.8, 1.42), "team", 2, skip="d")
        k.box((2.08, y + 1.2, -0.5), (2.14, y + 2.4, 0.5), "team", 1, skip="l")
        k.box((-2.14, y + 1.2, -0.5), (-2.08, y + 2.4, 0.5), "team", 1, skip="r")
    for s in (-1, 1):
        y = s * 7.15
        k.box((-2.3, y - 0.25, -1.5), (2.3, y + 0.25, 1.4), "steel", 1)
        for x in (-1.3, 1.3):
            thruster(k, (x, y + s * 0.2, 0.0), (0, s, 0), 0.5)
            thruster(k, (x, y, -1.5), (0, 0, -1), 0.3)
    for s in (-1, 1):
        x = s * 4.6
        for z in (-2.65, -0.65):
            for e in (-0.95, 0.95):
                k.tube((x + e, -7.0, z), (x + e, 7.0, z), 0.11, "steel", 6, 1)
        for i, y in enumerate((-5.4, -1.8, 1.8, 5.4)):
            warhead(k, x, y, i)
            k.box((min(s * 1.9, x), y - 0.2, -0.62), (max(s * 1.9, x), y + 0.2, -0.3), "graphite", 1)
            k.tube((s * 1.9, y, 0.7), (x + s * 0.7, y, -0.5), 0.09, "steel", 6, 0)
        for y in (-7.0, -3.6, 0, 3.6, 7.0):
            for e in (-0.95, 0.95):
                k.tube((x + e, y, -2.65), (x + e, y, -0.65), 0.08, "steel", 5, 0)
            k.tube((x - 0.95, y, -2.65), (x + 0.95, y, -0.65), 0.06, "steel", 5, 0)
        # Sails for the heat, over the racks.
        for y0, y1 in ((-6.6, -0.5), (0.5, 6.6)):
            a, b = sorted((s * 2.7, s * 5.0))
            k.box((a, y0, 1.55), (b, y1, 1.72), "radiator", 2)
            for q in (y0, y1 - 0.1):
                k.box((a - 0.05, q, 1.5), (b + 0.05, q + 0.1, 1.78), "steel", 0)
            for y in (y0 + 0.8, y1 - 0.8):
                k.tube((s * 1.8, y, 0.7), (s * 3.2, y, 1.6), 0.09, "steel", 6, 1)
    k.lathe((0, 0), [(1.36, 1.25), (2.1, 1.2), (2.45, 0.9)], "hull", 16)
    k.disc((0, 0), 2.45, 0.9, "graphite", 16)
    k.lathe((0, 0), [(1.75, 1.245), (2.02, 1.225)], "team", 16, 1, across=True)
    dish(k, (0, 0, 3.3), 1.35, (0.35, -0.35, 0.85))
    k.tube((0, 0, 2.4), (0, 0, 2.8), 0.2, "graphite", 8, 1)
    for y in (-6.0, 6.0):
        whip(k, (0.0, y, 1.36), 2.4, 0.8)
    for y in (-4.6, 4.6):
        wings(k, 7.7, 4.26, 3, y - 2.95, y + 2.95, 0.18, yoke=5.6, thick=0.12)
        for s in (-1, 1):
            k.tube((s * 1.9, y, 0.0), (s * 5.7, y, 0.0), 0.2, "graphite", 8, 2)


def hunter(k):
    """Slim and dark, flies head first: a radar in front, four tubes along its body, one large engine behind."""
    with k.at(Matrix.Rotation(math.radians(90), 4, "Y")):
        # Now Z points to where it flies.
        k.lathe((0, 0), [(-1.9, 0.75), (-1.6, 0.95), (1.3, 0.95), (1.75, 0.7)], "graphite", 8 / (1, 0.6, 0.36)[k.lod], smooth=False)
        k.disc((0, 0), -1.9, 0.75, "graphite", 8 / (1, 0.6, 0.36)[k.lod], up=False)
        k.lathe((0, 0), [(0.55, 0.985), (1.05, 0.985)], "team", 8 / (1, 0.6, 0.36)[k.lod], across=True, smooth=False)
        k.lathe((0, 0), [(-1.35, 0.98), (0.2, 0.98)], "foil", 8 / (1, 0.6, 0.36)[k.lod], smooth=False, lod=1)
        k.lathe((0, 0), [(1.75, 0.7), (2.0, 0.66), (2.5, 0.5), (2.85, 0.24), (2.95, 0.01)], "hull", 20)
        k.bell((0, 0), -2.75, 0.62, 0.95)
        for i in range(4):
            a = TAU * (i + 0.5) / 4
            c = (1.32 * math.cos(a), 1.32 * math.sin(a))
            k.lathe(c, [(-1.5, 0.36), (1.45, 0.36)], "hull", 14)
            k.disc(c, -1.5, 0.36, "graphite", 14, up=False)
            k.lathe(c, [(1.45, 0.36), (1.5, 0.40), (1.72, 0.40), (1.72, 0.30)], "steel", 14, 1, across=True)
            k.disc(c, 1.5 if k.on(1) else 1.45, 0.36, "graphite", 14)
            k.lathe(c, [(1.5, 0.27), (1.75, 0.22), (2.05, 0.1), (2.15, 0.01)], "team", 12, 1)
            for z in (-1.1, 0.0, 1.0):
                k.lathe(c, [(z, 0.36), (z + 0.02, 0.40), (z + 0.13, 0.40), (z + 0.15, 0.36)], "steel", 14, 0, across=True)
            for z in (-0.8, 0.8):
                k.tube((0.8 * math.cos(a), 0.8 * math.sin(a), z), (*c, z), 0.12, "steel", 6, 0)
    dish(k, (-0.9, 0, 1.45), 0.62, (-0.4, 0, 0.9), 1)
    whip(k, (0.5, 0, 0.95), 1.3, 0.4)
    for x in (-1.5, 1.2):
        for y in (-0.95, 0.95):
            thruster(k, (x, y, 0), (0, math.copysign(1, y), 0), 0.13)


def hunter_whole(k):
    # Its wings lie across the way it flies.
    hunter(k)
    with k.at(Matrix.Rotation(math.radians(90), 4, "Z")):
        pass
    for s in (-1, 1):
        for i in range(2):
            y0 = 1.9 + i * 1.75
            lo, hi = sorted((s * y0, s * (y0 + 1.66)))
            for face in (1, -1):
                z = face * 0.04
                points = [(-1.05, lo, z), (0.75, lo, z), (0.75, hi, z), (-1.05, hi, z)]
                points = points if face > 0 else [points[1], points[0], points[3], points[2]]
                k.group += 1
                k.face(points, [(0, 0.004), (5 / 32, 0.004), (5 / 32, 0.996), (0, 0.996)], "solar")
            for x in (-1.11, 0.75):
                k.box((x, lo, -0.07), (x + 0.06, hi, 0.07), "steel", 1)
            for y in (lo, hi - 0.06):
                k.box((-1.05, y, -0.07), (0.75, y + 0.06, 0.07), "steel", 0)
        k.tube((-0.15, s * 0.9, 0), (-0.15, s * 1.95, 0), 0.1, "graphite", 8, 2)


# ------------------------------------------------------------------------------------------------------------- models
def rocket(k):
    first_stage(k)
    second_stage(k, engine=False)
    fairing(k)
    boosters(k)


def core(k):
    first_stage(k)
    second_stage(k, engine=False)
    fairing(k)


def shifted(low, *parts):
    """The parts, with this height as their origin."""
    def build(k):
        with k.at(Matrix.Translation((0, 0, -low))):
            for part in parts:
                part(k)
    return build


# Heights of the origins, which `render/orbital.rs` knows too.
MODELS = {
    "SpaceRocket": rocket,
    "SpaceCore": core,
    "SpaceBooster": shifted(8.8, booster),
    "SpaceStage": shifted(9.3, lambda k: first_stage(k, open_top=True)),
    "SpaceUpper": shifted(17.2, second_stage, fairing),
    "SpaceCarrier": shifted(17.2, second_stage, lambda k: (
        k.disc((0, 0), 25.35, 1.82, "graphite", 28), k.lathe((0, 0), [(25.35, 1.2), (26.0, 0.8)], "ribs", 24),
        k.disc((0, 0), 26.0, 0.8, "steel", 24), k.lathe((0, 0), [(25.35, 1.72), (25.55, 1.72)], "foil", 28, 1))),
    "SpaceFairing": shifted(28.6, lambda k: fairing(k, (-0.25, 0.25), inside=True)),
    "Satellite": recon,
    "Icarus": laser,
    "OrbitalMissilePlatform": platform,
    "Hunter": hunter_whole,
}


def main():
    words = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    only = words[words.index("--only") + 1].split(",") if "--only" in words else list(MODELS)
    folder = None
    if "--preview" in words:
        i = words.index("--preview")
        folder, SHEET[0] = words[i + 1], words[i + 2]
    pl.reset()
    good = True
    for name in only:
        levels = []
        for lod in range(3):
            kit = Kit(lod)
            MODELS[name](kit)
            ob = kit.mesh(name if lod == 0 else f"{name}_lod{lod}")
            pl.bake_ao(ob, (28, 16, 10)[lod], ground=False, reach=3.0, floor=0.42)
            good &= pl.check(pl.export(ob, os.path.join(OUT, ob.name + ".glb")))
            levels.append(ob)
        if folder:
            for ob in bpy.data.objects:
                ob.hide_render = ob not in levels[:1]
            pl.shots(levels[:1], os.path.join(folder, name + ".png"), (1000, 760), ((1, -0.9, 0.6), (-0.6, -1, -0.7)), ground=False)
        for ob in levels:
            bpy.data.objects.remove(ob, do_unlink=True)
    if not good:
        raise SystemExit("a model breaks the contract")


if __name__ == "__main__":
    main()

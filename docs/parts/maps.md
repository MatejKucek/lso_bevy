# Maps

C#: `Render/Terrain/Gen/*.cs`, `RandomMapTerrain*.cs`, `TerrainClipmap`, `TerrainPropField.cs`, `Urban.cs`. Here:
`sim/maps.rs` (list, sizes, places of the bases), `sim/relief.rs` (makes the land), `sim/city.rs` (houses),
`render/land.rs` (land and water), `render/forest.rs`, `render/city.rs`.

## Controls

The screen before a match shows the maps, a picture of the chosen one with a mark for every player, its size, the
number of the land and how much forest there is; on the random map also how much water and mountains. A left click
goes on, a right click back.

    lso_bevy map <name> [km] [number] [players]
    lso_bevy bench map <name> [km] [units]
    lso_bevy shot far|near|low:<name>[:km[:number]] <file.png> [seconds] [units]

Names: plains, random, quad, strait, islands, highland, valley, metropolis. Sizes: 2, 4, 8, 16 and 32 km.

## What works

- The same number gives the same land, whatever the number of threads. "plains" of 4 km with two players is the land
  of before.
- Large forms, rain that cuts valleys, stones that slide, rivers and lakes, level ground for every base. The easiest
  way from the first base to each other one is made passable, with fords through water. A test walks through all maps.
- Eight places on every map, four on those of 2 km. On strait and islands everybody has a harbour and ships.
- Heights are kept in tiles of 256 m that copies share: digging copies only the tiles it touches. Roofs and the
  labels of the ways take memory only where there is something. After a change only the openings beside it are looked
  for again.
- The land is drawn in pieces that get coarser with the distance. Where a fine one meets a coarse one both have the
  same edge, so there are no cracks. Digging makes only the pieces anew that it touches.
- Forests are only there to look at, as in the original. They make room for houses, roads and pits.
- On "metropolis" houses stop units, views and shots, and fall when enough shells burst beside them.

## Left out, or simpler than in the original

- Nobody can go into the houses of a town. Only explosions harm them; one cannot order an attack on one.
- Of the kinds of random map there is one, "random", with wishes for water, mountains and forest.
- Nothing is kept on the disk: the land is made again for every match.
- The real maps (World, Europe) and the desert and snow of the original.
- Houses do not show on the small map.
- The quarters of "quad" have the same forms; the small roughness of the ground differs.
- The machine builds no shipyards: on strait and islands it has the harbour it gets at the start.

# Maps

C#: `Render/Terrain/Gen/*.cs`, `RandomMapTerrain*.cs`, `EarthGeography.cs`, `World128Map.cs`, `TerrainClipmap`, `TerrainPropField.cs`, `Urban.cs`. Here:
`sim/maps.rs` (list, sizes, places of the bases), `sim/relief.rs` (makes the land), `sim/earth.rs` (the Earth), `sim/city.rs` (houses),
`render/land.rs` (land and water), `render/forest.rs`, `render/city.rs`.

## Controls

The screen before a match has two pages. "Map" shows the maps under four headings, a picture of the chosen one with its
places, its size, climate, forests and number; on the random map also how much water and mountains. "Players" shows who
plays, on which side, where and how well, and the rules. A click on a player's mark and then on another place lets him
begin there; whoever was there gets his. A left click goes on, a right click back.

    lso_bevy map <name> [km] [number] [players]
    lso_bevy bench map <name> [km] [units]
    lso_bevy shot far|near|low:<name>[:km[:number]] <file.png> [seconds] [units]
    lso_bevy shot menu:map|players:<name>[:km[:number[:players]]] <file.png>

Names: plains, random, quad, strait, islands, highland, valley, metropolis, "red canyon", "frozen crown",
"emerald fjords", "crater lake", "fire isles", world. Sizes: 2, 4, 8, 16 and 32 km; the wild ones from 4 km, and world
16 or 32 km wide and half as high.

## What works

- The same number gives the same land, whatever the number of threads. "plains" of 4 km with two players is the land
  of before.
- Large forms, rain that cuts valleys, stones that slide, rivers and lakes, level ground for every base. The easiest
  way from the first base to each other one is made passable, with fords through water. A test walks through all maps.
- Eight places on every map, four on those of 2 km. On strait and islands everybody has a harbour and ships.
- "world" is the Earth: outlines, ranges, plateaus, deserts, 22 rivers with fords, straits that stay open for ships,
  narrow land that stays dry, passes through the mountains, and the cities that find room. Its eight places have names.
  One can walk between those on the same continent; whoever has the ocean within 2.2 km begins with a harbour.
- Four climates, temperate, desert, northern and volcanic, change the ground, the height of the snow, the forests and
  the dunes. They can be chosen on every map but the Earth, which has its own from place to place.
- Who swaps places with whom does not change the land.
- Heights are kept in tiles of 256 m that copies share: digging copies only the tiles it touches. Roofs and the
  labels of the ways take memory only where there is something. After a change only the openings beside it are looked
  for again.
- The land is drawn in pieces that get coarser with the distance. Where a fine one meets a coarse one both have the
  same edge, so there are no cracks. Digging makes only the pieces anew that it touches.
- Forests are only there to look at, as in the original. They make room for houses, roads and pits.
- On "metropolis" houses stop units, views and shots, and fall when enough shells burst beside them.

## Left out, or simpler than in the original

- Nobody can go into the houses of a town. Only explosions harm them; one cannot order an attack on one.
- The kinds of random map are maps of their own here. "Inland", "central sea" and "peninsulas" are missing, and only
  "random" has wishes for water and mountains.
- The choice of the last match is not kept after the game is closed.
- Nothing is kept on the disk: the land is made again for every match.
- The map of Europe. The Earth is a quarter as wide as the 128 km of the original, so its mountains are lower and
  fewer of its cities find room.
- Houses do not show on the small map.
- The quarters of "quad" have the same forms; the small roughness of the ground differs.

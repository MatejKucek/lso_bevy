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
    lso_bevy shot menu:map|slots|players:<name>[:km[:number[:players]]] <file.png>

Names: plains, random, quad, strait, islands, highland, valley, metropolis, "red canyon", "frozen crown",
"emerald fjords", "crater lake", "fire isles", "supreme isthmus", world. Sizes: 2, 4, 8, 16, 32, 64 and 128 km; the wild
ones from 4 km, "supreme isthmus" 32 or 64 km, and world from 16 km on and half as high as it is wide.

"Player slots", on both pages, is how many can play: 2, 4, 8, 16, 32, 48 or 64. A map that is too small for them grows to
the least size that has room, and one that is made smaller again keeps only as many players as fit.

## What works

- The same number gives the same land, whatever the number of threads. "plains" of 4 km with two players is the land
  of before.
- Large forms, rain that cuts valleys, stones that slide, rivers and lakes, level ground for every base. The easiest
  way from the first base to each other one is made passable, with fords through water. A test walks through all maps.
- Up to 64 places on every map (`sim/places.rs`). The first eight are where they were; for more all are spread anew, at
  least 490 m apart. How many a small one holds depends on its form: most 2 km maps four. Teams that are dealt out by the
  buttons begin beside each other. On strait and islands everybody has a harbour and ships, an Easy computer player only half
  the warships. The first ships lie off the base, or as far aside as it takes to be out of reach of those of the others
  (`anchorage` in `sim/scenario.rs`). On islands of 2 km there is not always room for that.
- "supreme isthmus" is made after the famous map of *Supreme Commander*: two large lands, one in the south-west and one in
  the north-east, two seas with small islands, and one bridge of land in the middle. Both halves are the same, turned
  around, so nobody has the better one.
- "world" is the Earth: outlines, ranges, plateaus, deserts, 22 rivers with fords, straits that stay open for ships,
  narrow land that stays dry, passes through the mountains, and the cities that find room. Its 64 places are states ([world](world.md)).
  One can walk between those on the same continent; whoever has the ocean within 2.2 km begins with a harbour.
- Four climates, temperate, desert, northern and volcanic, change the ground, the height of the snow, the forests and
  the dunes. They can be chosen on every map but the Earth, which has its own from place to place.
- Who swaps places with whom does not change the land.
- Heights are kept in pieces of 128 m that copies share: digging copies only the tiles it touches. Roofs and the
  labels of the ways take memory only where there is something. After a change only the openings beside it are looked
  for again.
- The land is drawn in pieces that get coarser with the distance. Where a fine one meets a coarse one both have the
  same edge, so there are no cracks. Digging makes only the pieces anew that it touches.
- A land that took more than a second to make is kept on the disk (`src/sim/kept.rs`), in `%LOCALAPPDATA%\lso_bevy\lands`
  or `~/.cache/lso_bevy/lands`: the last eight, 100 MB each at most. The same map with the same seed and bases then starts
  sooner, and is the same in every height: a square map of 128 km in 17 s rather than 24, the Earth of 64 km in 4.4 rather
  than 7.3, all from start to picture (i5-12600K). Only the coarse grid and the forests are in the file; the fine heights are
  worked out again. A change in the code that makes lands makes all files invalid. One can delete them at any time.
  `bench map` always makes the land anew.
- Forests are only there to look at, as in the original. They make room for houses, roads and pits.
- On "metropolis" houses stop units, views and shots, and fall when enough shells burst beside them.

## Oil and ore

Code: `sim/riches.rs`; the colours are in `render/heat.rs`. All of it follows from the land and its number, and everybody may
see it: overlays "Oil" (`[`) and "Ore" (`]`). They come by themselves while one looks for a place for a refinery, a rig or a
pit, and the line beside the mouse says how much there is.

**Oil**, as a multiple of what a refinery brought everywhere before (0.5 a second):

| Where | Times the usual |
|---|---|
| Most of the land, and whole regions | nothing: no refinery can be built there |
| Within 170 m of every place where somebody could begin, fading out up to 300 m | 0.75 |
| One field for everybody who plays, 800 to 1100 m from the base, 520 to 650 m on small maps | 2.5 in the middle |
| Fields of chance, 1000 m or more from every base, less on small maps | 1.5 to 4.5 in the middle |

A rig brings 5 a second times this: 0.16 in shallow water up to 0.8 from 22 m of depth on, and more above a field, up to
about 2.4. So a rig in the deep brings more than the best refinery. Who begins on an island has his own field below the sea,
if there is deep water in reach.

**Ore**, as a multiple of the steel from a load before:

| Where | Times the usual |
|---|---|
| Within 300 m of every place where somebody could begin | 1.0 |
| Flat land | 0.4 to 0.85 |
| Lodes in flat land; everybody who plays has one, 250 to 660 m from the base | up to 2.2 |
| Mountains, by height and by how steep the land is around the place | up to 4.2 |

A deep pit brings more than a shallow one everywhere, as before.

- The place counts for a building, and for a pit the mean of what is under it when it is staked.
- The small patches at home are at all places of the map, whether somebody begins there or not, so the colours do not give away
  where the enemy lives. The fields of those who play do lie near them.
- On "quad" all four quarters are equally rich.
- Test fields and sandboxes have the same everywhere, 1.0. `lso_bevy bench match ... even` plays matches that way, to compare.

## Left out, or simpler than in the original

- Nobody can go into the houses of a town. Only explosions harm them; one cannot order an attack on one.
- The kinds of random map are maps of their own here. "Inland", "central sea" and "peninsulas" are missing, and only
  "random" has wishes for water and mountains.
- The choice of the last match is not kept after the game is closed.
- The first match on a land of 128 km has to wait for it: 10 s for the Earth, 32 s for a square map, which needs about 8 GB
  of memory with 64 players.
- The map of Europe. The Earth of the original is always 128 km wide; on smaller ones here the mountains are lower and fewer
  cities find room.
- Houses do not show on the small map.
- The quarters of "quad" have the same forms; the small roughness of the ground differs.

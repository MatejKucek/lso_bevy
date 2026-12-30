# Works: roads, walls, land, market, keeping buildings

Code: `src/sim/works/` (rules), `src/game/works.rs` (mouse, market sheet, building card), `src/render/works.rs`
(bridges, gates, trenches, borders), `src/render/paving.rs` (the surface of roads). Everything a player can order is one `works::Job`, sent as
`Command::Works(job)`. Look at it with `lso_bevy shot works|gate|bridge|borders|sheets <file> [seconds]`.

## Controls

- Space, then 4: sandbags (Q), concrete wall (W), boom barrier (E), iron gate (R), road (T), trench (A), level
  ground (S). Drag from one end to the other, or click both ends. Roads and walls go on from the last place until a
  right click; a second right click or Esc puts the tool away. The line at the bottom says the price, or why it
  cannot be there.
- Right click with infantry on an own bunker: go in. On an own trench: line up in it.
- Right click with workers on a damaged own building: repair it.
- Click on an own building: its card with health, goods, trade levels (stores), Demolish, Repair, Deliver
  first, Whole wall, Everybody out.
- Del demolishes the chosen building, Shift+Del the whole wall. M opens the market; Shift buys or sells five loads.

## What works

- **Demolish**: a site gives everything back; a finished building half its money and goods and all its people.
- **Repair**: a building that has not been hit for 10 s repairs itself (1 health per tick). Workers repair a
  building that is marked (1 health and $1 per tick each, up to 8). Engineers repair damaged vehicles and buildings
  within 120 m for money.
- **Walls**: pieces of 8 m along the line, in any direction. A concrete wall over a road leaves an iron gate there,
  sandbags a boom barrier. Only those who attack and stand right in front of a wall shoot at
  it by themselves.
- **Gates**: the map for finding ways is one for everybody and leads through gates. A gate opens for its owner and
  his friends within 24 m; enemies are held back in front of it and shoot it.
- **Bunkers**: 8 people stand on the roof, shoot as always and cannot be hit; they die with the bunker.
- **Trenches**: dug by the infantry that is sent, at 4 s per metre and person; whoever is in one takes half the
  damage. They belong to nobody once they are there: enemies can use them, too.
- **Roads**: 20 m wide, $8 per 100 m, ends snap to other roads (10 m). Land units drive twice as fast on them, a
  road counts half in the search for ways, and it carries over water and pits. Where there is no road, a chunk
  has no list of road cells and nothing is asked.
- **Land**: every finished building claims the land around it (48 m cells, radii and weights of the C# version); the
  strongest claim wins, a new one has to be 1.3 times as strong, and land without a building is lost after a while.
  Nobody builds on the land of an enemy.
- **Market**: prices for steel, oil, chips and people rise by 1 for every 8 bought, fall for what is sold, and
  come back to the usual ones; a fee of 10 % (5 % at a trade depot). A truck comes from the nearest edge of the map (from 3 km away, if that is farther), unloads or loads 20 at the store and
  leaves again; who shoots it has the damage done. Stores can buy up to one level and sell above another by
  themselves.
  Among the states of the world they trade with each other instead ([world](world.md)).
- **Side by side**: buildings with less than 22 m between them hand goods to each other without workers.
- **Level ground**: workers take a rectangle (16 to 400 m) to the height at which it was begun. Every building
  levels the ground under it when it is placed; steeper than 30° is refused.

## Left out, compared with C#

- Ships, helicopters and planes of the market; only trucks.
- Taking a road away, and gates that appear when a road is led through a wall that is already there.
- Several ways per player around closed gates (enemies attack the gate instead of looking for another way).
- Ramps and graded roads, and carrying the earth away while levelling; the land stays level after a demolition.
- Player routes from store to store: "Deliver first" instead.
- Blueprints, medics, the field repair perk. The machine builds walls and trenches (`machine.md`),
  but no gates and no roads.

## Different from C#

- C# has no rule for enemy land, and a player cannot demolish or get anything back; both were asked for.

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

## Convoys, an experiment (off unless chosen)

Code: `src/sim/convoy.rs`, and `ride` in `src/sim/work.rs`. Switch: "Goods" under Rules in the menu, or
`lso_bevy map plains 4 7 2 convoys`. It counts for everybody in the match. Without it nothing is different.

- Nobody builds trucks for goods. The planner decides as always what goes where, but a truck (or a ship, where there is no way
  over land) is there at once at the source, loads, drives, unloads and is gone. It obeys nobody.
- The fee is $2 and $2 for each 200 m that has begun, half for ships, paid when it leaves. No way found, or the source is lost
  before it has loaded: the fee comes back.
- **Each convoy has to be worth its money.** What is spent is set for each building with the "Convoys" button on its card; a
  producer says what is spent to empty it, everybody else what is spent to supply it:

| | It leaves with | Goods worth 4 times the fee |
|---|---|---|
| if worth it (usual) | 20, or all that is needed; after 15 s with 6 | yes, for 15 s; always when emptying a producer |
| at once | 6, a producer 20 | no |
| only full | a full truck, or 100 by ship; after 60 s with 6 | yes, for 60 s; always when emptying a producer |
| none | nothing: workers carry it, slowly and for nothing | |

- Without money for the fee nothing goes, and what is more urgent gets the money first. Money comes in without goods, so
  this ends by itself.
- Shot: goods and fee are lost, the player is told, and nothing goes that way for 30 s, then 60, 120 and 240 s if it happens
  again within five minutes. The supply overlay (F11) shows such ways as red dashes.
- The card says why goods do not come: none to be had, too little for a load, not worth the fee, no money, way not safe.
- At most 32 under way for each side, and one every 3 s from the same building.
- Building sites get their goods the same way. Workers dig, build walls, repair and level.
- Trucks, cargo ships and helicopters can still be built, but only carry people.
- Computer players raid and guard ways in such matches (`machine.md`).

Measured on 30 December 2026, General and Medium. Medians of the same map, seed and seat.

| | Minute | Output | Army |
|---|---|---|---|
| everybody or nobody (plains, islands, seeds 5 and 6) | 10 | +29 % | +18 % |
| the same | 14 | +29 % | +46 % (plains -43 %, islands +75 %) |

- Fees take 12 % of the income instead of 15 % before each convoy had to be worth it, for 15 % fewer trips and the same output.
- Workers who carry what goes less than 200 m to a factory made a side weaker (army -23 % at minute 12), and those who carry it
  to building sites cost a fifth of the buildings. So convoys do that too.
- **On open land convoys can hardly be raided.** Before there was oil and ore of different worth (below), all buildings of a
  base stood within some 400 m, under its guns: 0.04 % of the goods were lost at most. What can be raided there are the trucks of the market, which come from the edge of the map. On
  islands 2 to 3 % were lost and on strait 4 to 6 %, nearly all to warships.

- Computer players that raid and guard against some that do not (`tame:b`, seeds 5 to 8, both seats): on plains 8 trucks of the market
  shot and 1 lost in eight matches of 12 minutes, army +22 %, kills +18 % at minute 12, but -6 % and -28 % at minute 8. On
  strait and islands not a single difference. On 8 km (4 matches) one truck, army -12 %: the way is too long.
- In matches on plains no group ever went to guard a way: whoever raids there is so close to the base that its usual defence
  meets him. Only a test shows that they go.
- Medium against Easy, up to 26 minutes: 4 of 4 won on plains, 2 of 4 on islands, where the others had no end.

**With oil and ore that differ from place to place** (`maps.md`), 31 December 2026. Medium Generals with convoys, seeds 5 to 8, means
of eight sides, against the same matches with `even`:

| Minute 12 | plains | strait | islands |
|---|---|---|---|
| Steel made | +11 % | +7 % | +40 % |
| Oil made | +29 % | +11 % | -41 % |
| Army, with what was lost | +2 % | +2 % | -3 % |
| Fees, share of the income | 21 % instead of 14 % | 24 % instead of 16 % | 10 % instead of 11 % |
| Goods lost | 0.1 % instead of none | 7 % instead of 5 % | 4 % instead of 3 % |

- On islands there is room for few refineries in the small patch at home, and one rig is mostly enough for what the army needs. A
  computer player builds a second one only when its stock of oil is low.
- Nobody is slower for it at the start: at minute 4 armies are within 5 % of those before.
- **The war moves out of the bases.** On plains 68 % of all attackers were sent to places more than 550 m from every headquarters,
  mostly oil fields. On even ground it was not one of 395.
- So it is armies that fight for the fields; a few vehicles that wait for trucks do not get there. Bands of cars made for that alone
  lost 15 of 23 and shot next to nothing in four matches, and whoever sent them had 5 % less army at minute 12. So nobody makes them.
- On maps of 4 km hardly any band leaves now, on 8 km about one for each side. There raiders had 7 % more army and 29 % fewer
  losses at minute 12, but that is only four matches.
- Medium against Easy again: 4 of 4 won on plains in 18 to 24 minutes, 2 of 4 on islands.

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

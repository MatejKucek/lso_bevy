# LSO in Bevy

`stride_flow`, a real-time strategy game written in C# (StaticEcs, MonoGame), rebuilt in Rust with Bevy 0.20.1. It began as
a proof of concept with one question: can Bevy carry the scale of the game, 100,000 units at 20 ticks a second with the
picture at 60 frames? It can, so the rest of the game follows part by part.

## Run

```powershell
cargo run --release                      # the menu, then a match against the machine
cargo run --release -- world             # 64 states with diplomacy: choose one on the map
cargo run --release -- world Poland      # the same, at once as Poland
cargo run --release -- strait            # a match with the sea between the bases
cargo run --release -- map islands 8     # a match on another map, here 8 km wide
cargo run --release -- arms              # a small battle with all special weapons
cargo run --release -- air 80            # two airfields fight each other
cargo run --release -- clash 100000      # two armies march into each other
cargo run --release -- showcase          # every unit and building side by side; also .\showcase.ps1
cargo run --release -- bench             # how long a tick takes, no window
cargo run --release -- bench match 20    # 20 minutes of two machines against each other, no window
cargo run --release -- bench balance     # what every unit is worth in battle, beside what it costs
cargo run --release -- shot front a.png 8 20000   # picture and frame times, no window
cargo run --release -- controls          # tries keys and mouse by itself, no window
cargo run --profile dist                 # a tick 8 % faster, but a build takes several times longer
cargo test --release
```

Rust 1.97 or newer, and a graphics card with Vulkan or Metal. The first start takes some seconds longer, until all shaders are
compiled.

**F1 shows all keys in the game.** The most important ones: Tab makes units, Space builds, right click sends, Q attacks,
Z patrols, M is the market, N research, U the other players, K the satellites, Ctrl + number makes a group, Esc opens the menu.

### Models and textures

They come from the C# version; `tools/import_assets.sh` copies them again, with two coarser levels of each model
(`_lod1`, `_lod2`) and the textures the models name (`assets/textures/models`, 205 MB). What a model file contains is
written in the C# version's `projects/blender/ASSET_CONTRACT.md`; `src/render/models.rs` reads it and
`assets/shaders/mass.wesl` draws it. The rocket and the satellites are made here instead, by `tools/space_models.py` (run in
Blender) and `tools/space_trim.py` (their texture).

The nine jets (`Air_*.glb`) are made from the "Low Poly Jets" pack, which is somebody else's work: its own licence
applies to them. Many other models and textures are made from purchased packs. The ground textures are from Poly Haven (CC0).

## What is in it

| Part | Here | More |
|---|---|---|
| Finding ways: portals, funnel, flow fields per 128 m chunk, worker threads | `src/nav` | |
| Bodies that push each other, formations, orders, patrols, guards, lines | `src/sim/push.rs`, `travel.rs`, `orders.rs`, `plans.rs` | [interface](docs/parts/interface.md) |
| Sight, fog of war, radar, sonar, jamming; signs for far units, map in the corner | `src/sim/sight.rs`, `vision.rs` | [eyes](docs/parts/eyes.md) |
| Targets, turrets, guns, missiles, artillery, armour table, all units and weapons | `src/sim/fight.rs`, `rounds.rs`, `weapons.rs`, `units.rs` | [balance](docs/parts/balance.md) |
| Kinds of ammunition, smoke, mines, missile defence, ICBMs, stances, experience | `src/sim/arms.rs`, `ammo.rs`, `mines.rs`, `defence.rs`, `smoke.rs` | [arms](docs/parts/arms.md) |
| 66 steps of research, four regimes, war, peace, alliances, gifts, up to 64 players | `src/sim/nation` | [nation](docs/parts/nation.md) |
| The world: 64 states at peace, with trade, threats, demands, gifts, alliances and tension | `src/sim/states.rs`, `src/sim/nation/regard.rs`, `src/sim/works/barter.rs`, `src/game/world.rs`, `atlas.rs` | [world](docs/parts/world.md) |
| The Earth and 14 other maps from 2 to 128 km, four climates: rivers, mountains, islands, forests, towns | `src/sim/maps.rs`, `earth.rs`, `relief.rs`, `city.rs`, `src/render/land.rs` | [maps](docs/parts/maps.md) |
| Battle groups, fronts, operations, ferries, templates for bases, own unit designs | `src/sim/groups.rs`, `fronts.rs`, `operations.rs`, `ferry.rs`, `layouts.rs`, `designs.rs` | [command](docs/parts/command.md) |
| Launch pads, satellites that see, burn, bomb or hunt, and their defence | `src/sim/orbital`, `src/game/orbital.rs` | [orbital](docs/parts/orbital.md) |
| Goods, money, people, production, pits, workers and trucks | `src/sim/economy.rs`, `work.rs`, `pit.rs` | below |
| Roads, walls, gates, trenches, bunkers, territory, market, repair, demolition, level ground | `src/sim/works` | [works](docs/parts/works.md) |
| Ships, submarines, oil rigs, transports | `src/sim/ships.rs`, `transport.rs` | [naval](docs/parts/naval.md) |
| Planes, helicopters, airfields, carriers, paratroopers | `src/sim/air.rs`, `airfield.rs`, `para.rs` | [air](docs/parts/air.md) |
| Computer players that use nearly all of this: five characters, four levels | `src/sim/machine` | [machine](docs/parts/machine.md) |
| Sky, weather, water, wakes, wrecks, ranges and danger over the picture, statistics | `src/render/weather.rs`, `water.rs`, `overlays.rs`, `src/game/score.rs` | [look](docs/parts/look.md) |
| Matches with people at other machines | `src/net/`, `src/sim/claims.rs` | [net](docs/parts/net.md) |
| Recordings of matches, and whether they go the same way again, here or elsewhere | `src/sim/record.rs`, `sums.rs`, `src/replay.rs` | [record](docs/parts/record.md) |
| Menu, order buttons, groups, news, speed, end of a match | `src/game` | [interface](docs/parts/interface.md) |
| Simulation on its own thread; instanced units with baked animation, four levels of detail | `src/sim/runner.rs`, `src/render` | |

### Economy

Workers dig ore in a pit and carry it to a steel mill. Refineries bring oil, chip factories turn steel into chips.
Goods lie in buildings and have to be carried; money and people belong to a side as a whole. A building costs money and
people at once, then stands as a site until all its goods have been brought. Factories take orders from one queue
per side and pay when they begin. Workers and trucks find their errands themselves: sites first, then factories that
run low, then full producers; all others dig. Who is sent somewhere by the player stays there until told to work.

Stores are those of the C# version. Costs and build times are not: they follow from what things cost in reality and from
what they are worth in a battle ([balance](docs/parts/balance.md)). The match runs at four times the money income of the
C# version, so that something happens within minutes.

Four things differ from the C# version on purpose:

- **The picture never waits for the simulation.** C# locks the world for a whole frame or tick. Here each tick leaves
  a snapshot behind, and the picture blends between the last two (design of task 109, its last phase).
- **Edits of the map never wait for searches.** The map cannot change; an edit makes a new one that shares all
  untouched chunks (`src/nav/grid.rs`), while running searches finish on the old one.
- **Pits have terraces that can be walked everywhere** instead of a spiral road between steep walls. A growing pit
  therefore closes no ground, and no route has to be searched again.
- **One planner instead of routes, a job board and crews.** It adds up what is under way from what carriers are doing,
  so no reservation can outlive the one who made it (`src/sim/work.rs`).

A run with `repeatable` gives the same battle bit for bit, whatever the number of threads (there is a test for it).

## Numbers

24 December 2026, i7-13700, RTX 3060, 1920 × 1080, 4× MSAA, above-normal priority, no other program busy. Milliseconds.

A tick with 100,000 units, on the 10 km course of the C# bench (`SpiralPush`, `NavGoals`), budget 50, one run each:

| | Bevy average | p95 | p99 | C# average | p95 | p99 |
|---|---|---|---|---|---|---|
| all to one point (`spiral`) | 23.4 | 26.1 | 28.0 | 49.7 | 51.5 | 53.0 |
| everybody to a place of his own (`goals`) | 23.5 | 26.8 | 28.4 | 35.8 | 39.0 | 47.2 |
| two armies in battle (`clash`) | 19.1 | 21.6 | 22.8 | not measured | | |
| the same with a working base behind each (`war`) | 21.3 | 25.1 | 27.0 | not measured | | |

This is not a comparison of equals: the two do not do the same work in a tick. In `goals` the C# version still had 74,000
units waiting for a route at the end, this one none. With other programs using the whole processor these ticks take about
4 ms more. All that came after the economy (sight, fog, radar, ships, aircraft and the rest) costs about 5 ms.

A frame, with the simulation running beside it; the first three are medians of three runs:

| | p50 | p95 | p99 | graphics card |
|---|---|---|---|---|
| `shot map`, 100,000 units | 10.3 | 13.6 | 16.0 | 3.3 |
| `shot clash`, 100,000 units | 12.4 | 16.1 | 18.7 | 5.3 |
| `shot front`, 20,000 units up close | 9.1 | 14.1 | 16.3 | 9.9 |
| `shot base`, one minute | 7.3 | 8.6 | 9.3 | 3.5 |

The goal of the C# version is p99 ≤ 16.7. `clash` misses it by 2 ms; simulation and picture share the processor there. In
`front` one single frame of each run takes 0.1 to 0.3 s.

Tried on 29 December 2026 on another computer (i5-12600K, RTX 5070 Ti), with other programs busy, so only what differs
between alternating runs counts:

- **Profile `dist`** (thin LTO, one codegen unit): the same battle of 40,000 units takes 5 % fewer processor cycles, the
  median tick 5.2 instead of 5.8 ms. No difference to be seen in frames.
- **mimalloc**: no difference, neither in ticks nor in frames. Not used.
- **Fewer threads** (12, 10, 8 or 6 for the simulation, 2 for finding ways): 14 and 4 had the shortest ticks with 100,000
  units, and 12 to 8 did not make frames any smoother. 6 brought the p99 of frames from 24 to 22 ms, but a tick in `clash`
  then takes twice as long.
- **The slow frame in `front`** did not show there: 1,700 frames, none above 20 ms. Meshes of units are hardly its cause:
  one takes at most 2 ms to make. While zooming in for the first time the buffer for all meshes grows once, which takes
  10 to 25 ms. Larger buffers from the start avoid that, but take 0.5 GB more and leave p99 as it is.

## What is missing

All large systems of the C# version have a part here, but not every part is whole: what each one leaves out is written at
its end in `docs/parts`. The largest gaps are the map of Europe and what the computer players do not do yet
(operations in phases, attacks planned together, gifts for allies). The C# version has neither sound nor saved games, so they are
not here either.

# LSO in Bevy

`stride_flow`, a real-time strategy game written in C# (StaticEcs, MonoGame), rebuilt in Rust with Bevy 0.20.1. It began as
a proof of concept with one question: can Bevy carry the scale of the game, 100,000 units at 20 ticks a second with the
picture at 60 frames? It can, so the rest of the game follows part by part.

## Run

```powershell
cargo run --release                      # the menu, then a match against the machine
cargo run --release -- strait            # a match with the sea between the bases
cargo run --release -- map islands 8     # a match on another map, here 8 km wide
cargo run --release -- arms              # a small battle with all special weapons
cargo run --release -- air 80            # two airfields fight each other
cargo run --release -- clash 100000      # two armies march into each other
cargo run --release -- bench             # how long a tick takes, no window
cargo run --release -- bench match 20    # 20 minutes of two machines against each other, no window
cargo run --release -- shot front a.png 8 20000   # picture and frame times, no window
cargo run --release -- controls          # tries keys and mouse by itself, no window
cargo test --release
```

Rust 1.97 or newer, and a graphics card with Vulkan or Metal. The first start takes some seconds longer, until all shaders are
compiled.

**F1 shows all keys in the game.** The most important ones: Tab makes units, Space builds, right click sends, Q attacks,
Z patrols, M is the market, N research, U the other players, K the satellites, Ctrl + number makes a group, Esc opens the menu.

### Models and textures

They come from the C# version; `tools/import_assets.sh` copies them again. Nine jets there (`Air_*.glb`) belong to a pack
of models by somebody else and are not in this repository; without them the game shows its own planes instead. The ground textures
are from Poly Haven (CC0).

## What is in it

| Part | Here | More |
|---|---|---|
| Finding ways: portals, funnel, flow fields per 128 m chunk, worker threads | `src/nav` | |
| Bodies that push each other, formations, orders, patrols, guards, lines | `src/sim/push.rs`, `travel.rs`, `orders.rs`, `plans.rs` | [interface](docs/parts/interface.md) |
| Sight, fog of war, radar, sonar, jamming; signs for far units, map in the corner | `src/sim/sight.rs`, `vision.rs` | [eyes](docs/parts/eyes.md) |
| Targets, turrets, guns, missiles, artillery, armour table, all units and weapons with the numbers of C# | `src/sim/fight.rs`, `rounds.rs`, `weapons.rs`, `units.rs` | |
| Kinds of ammunition, smoke, mines, missile defence, ICBMs, stances, experience | `src/sim/arms.rs`, `ammo.rs`, `mines.rs`, `defence.rs`, `smoke.rs` | [arms](docs/parts/arms.md) |
| 66 steps of research, four regimes, war, peace, alliances, gifts, up to eight players | `src/sim/nation` | [nation](docs/parts/nation.md) |
| Eight maps from 2 to 32 km: rivers, mountains, islands, forests, towns | `src/sim/maps.rs`, `relief.rs`, `city.rs`, `src/render/land.rs` | [maps](docs/parts/maps.md) |
| Battle groups, fronts, operations, ferries, templates for bases, own unit designs | `src/sim/groups.rs`, `fronts.rs`, `operations.rs`, `ferry.rs`, `layouts.rs`, `designs.rs` | [command](docs/parts/command.md) |
| Launch pads, satellites that see, burn, bomb or hunt, and their defence | `src/sim/orbital`, `src/game/orbital.rs` | [orbital](docs/parts/orbital.md) |
| Goods, money, people, production, pits, workers and trucks | `src/sim/economy.rs`, `work.rs`, `pit.rs` | below |
| Roads, walls, gates, trenches, bunkers, territory, market, repair, demolition, level ground | `src/sim/works` | [works](docs/parts/works.md) |
| Ships, submarines, oil rigs, transports | `src/sim/ships.rs`, `transport.rs` | [naval](docs/parts/naval.md) |
| Planes, helicopters, airfields, carriers, paratroopers | `src/sim/air.rs`, `airfield.rs`, `para.rs` | [air](docs/parts/air.md) |
| Computer players that use nearly all of this: five characters, four levels | `src/sim/machine` | [machine](docs/parts/machine.md) |
| Sky, weather, water, wakes, wrecks, ranges and danger over the picture, statistics | `src/render/weather.rs`, `water.rs`, `overlays.rs`, `src/game/score.rs` | [look](docs/parts/look.md) |
| Menu, order buttons, groups, news, speed, end of a match | `src/game` | [interface](docs/parts/interface.md) |
| Simulation on its own thread; instanced units with baked animation, four levels of detail | `src/sim/runner.rs`, `src/render` | |

### Economy

Workers dig ore in a pit and carry it to a steel mill. Refineries bring oil, chip factories turn steel into chips.
Goods lie in buildings and have to be carried; money and people belong to a side as a whole. A building costs money and
people at once, then stands as a site until all its goods have been brought. Factories take orders from one queue
per side and pay when they begin. Workers and trucks find their errands themselves: sites first, then factories that
run low, then full producers; all others dig. Who is sent somewhere by the player stays there until told to work.

Costs, build times and stores are those of the C# version. The match runs at four times its money income, so that
something happens within minutes.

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

23 December 2026, i7-13700, RTX 3060, 1920 × 1080, 4× MSAA, one run each with above-normal priority while other
programs were using most of the processor. Milliseconds. They are from the version before ships, aircraft, base works, special weapons, research, maps, battle groups, satellites and weather; measured
in turns with and without each part, ships add 0.5 ms and base works 1 ms to the tick of the battle below. The tables
will be measured again when all parts are in.

A tick with 100,000 units, on the 10 km course of the C# bench (`SpiralPush`, `NavGoals`), budget 50:

| | Bevy average | p95 | p99 | C# average | p95 | p99 |
|---|---|---|---|---|---|---|
| all to one point (`spiral`) | 18.4 | 22.8 | 26.1 | 49.7 | 51.5 | 53.0 |
| everybody to a place of his own (`goals`) | 19.9 | 22.5 | 23.8 | 35.8 | 39.0 | 47.2 |
| two armies in battle (`clash`) | 13.7 | 14.8 | 15.2 | not measured | | |
| the same with a working base behind each (`war`) | 14.0 | 15.1 | 15.8 | not measured | | |

This is not a comparison of equals. The C# version knows ships, aircraft, roads and much more, and pays for
some of it in every tick. The Bevy numbers contain searching for targets (about 5 ms), which the C# bench does not list.
In `goals` the C# version still had 74,000 units waiting for a route at the end, this one none.

A frame, with the simulation running beside it:

| | drawn | p50 | p95 | p99 | graphics card | tick p95 |
|---|---|---|---|---|---|---|
| `shot map`, 100,000 units | 106,000 | 10.3 | 12.2 | 13.1 | 6.1 | 21.8 |
| `shot clash`, 100,000 units | 121,000 | 11.5 | 14.1 | 14.8 | 6.4 | 21.4 |
| `shot front`, 20,000 units up close | 12,000 | 9.1 | 10.9 | 12.0 | 7.6 | 6.7 |
| `shot base`, after three minutes of building | 184 | 10.0 | 11.7 | 15.9 | 6.4 | 1.6 |

The goal of the C# version is p99 ≤ 16.7; all four meet it. Frame times depend on what else uses the graphics card:
an earlier run of `front`, with other programs busy, had a p99 of 20.1.

## What is missing

All large systems of the C# version have a part here, but not every part is whole: what each one leaves out is written at
its end in `docs/parts`. The largest gaps are the real maps (World, Europe) and what the computer players do not do yet
(walls, submarines, carriers, paratroopers, help for allies). The C# version has neither sound nor saved games, so they are
not here either.

# Machine: computer players that use every system

| What | Where (`src/sim/machine/`) | C# |
|---|---|---|
| What it knows: its own things, what its side sees, what it remembers | `senses.rs` | `AiPerception` |
| Money, goods, workers, pits, the next building | `economy.rs` | `AiEconomyPlanner`, `AiDirector` |
| Where buildings go | `sites.rs` | `AiPlacementPlanner` |
| What the factories make, own designs | `production.rs`, `power.rs` | `AiForcePlanner` |
| Base defence, scouts, groups, attack and retreat | `war.rs` | `AiDefense`, `AiOffense` |
| Air strikes | `air.rs` | `AiAirOps` |
| Warships and landings | `sea.rs` | `AiNavalOps`, `AiTransport` |
| Research, offers, rockets, turrets | `affairs.rs` | `AiDirectorPlanner` |
| Satellites | `orbit.rs` | `AiOrbitalOps` |
| Levels and characters | `traits.rs` | `AiProfiles` |

It gives the same `Command`s as a player. `Senses` is the only place that looks at things of others, and it takes only
what `Seen`, `Building::noticed` and the vision of its side allow; everything else reads the senses.

## Choosing an opponent

On the first screen every computer player has a level and a character (the last button of its line).

| Level | Thinks every | Workers | |
|---|---|---|---|
| Easy | 3.2 s | 60 | neither trades nor answers what it sees, attacks only when twice as strong, no rockets |
| Medium | 1.6 s | 160 | rockets after 15 minutes |
| Hard | 0.8 s | 260 | four building sites at once, attacks earlier, rockets after 10 minutes |
| Brutal | 0.8 s | 260 | as Hard, and half as much money and people again (`Rules::gift`): the only advantage a player does not have |

| Character | |
|---|---|
| General | a bit of everything |
| Raider | comes early, with less behind it |
| Warden | bunkers, turrets and rockets; comes late |
| Airman | three times as many aircraft |
| Old | the simple one there was before (`src/sim/base.rs`) |

## How it works

- Each mind does one step of its thinking per tick at most, and the minds take turns (`think` in `mod.rs`).
- Building: every kind has a worth, what it brings each second for what it costs; the best one that can be paid is built.
  Whoever gives or takes goods stands beside a store, because neighbours hand goods on without a carrier.
- Trade: each store buys what the factories next to it lack, and sells what is too much. An island that no truck from
  outside reaches makes its own chips.
- Units: a table of how much each kind hurts each armour, and what it withstands (`power.rs`, fitted to `bench duel`), against
  all it has met. Every 75 s it draws a design of its own that is better than the catalog.
- It attacks the weakest place it knows when it is stronger by its nerve squared, goes back at odds below 0.45, and sends the
  next ones after the first. As long as it has seen no building, it goes and looks where a base may be:
  opposite its own one, or with more than eight places at the nearest of them.
- Where one cannot walk to the enemy, warships shell what they reach, and an army goes over with cargo ships to the shore
  that is guarded least.
- A rocket goes where the most stands together, never where it would hit itself.

## Measuring

`lso_bevy bench match [minutes] [maps:..] [seeds:..] [a:General] [b:Old] [la:Medium] [lb:Hard] [both] [players:2] [teams:2] [log]` plays
several matches at the same time, each on one thread, and prints a table; `log` tells every two minutes how each side gets on.
`lso_bevy bench crowd <map> [km] [players] [teams] [minutes]` plays one match of up to 64 machines, tells for each minute how
long the ticks took and which part of them the longest, and looks for what must never be, such as units in walls.
`lso_bevy bench duel [money]` lets every kind of land unit fight every other for the same money.

Medium against the old opponent, 24 December 2026, seed 11, each map also with the places swapped. The new one won all ten:

| Map | Minutes | Units lost, new : old |
|---|---|---|
| plains | 13, 15 | 27 : 602, 56 : 657 |
| quad | 14, 14 | 32 : 594, 34 : 579 |
| islands | 17, 25 | 2 : 632, 183 : 1030 |
| strait | 15, 19 | 41 : 610, 32 : 783 |
| random | 15, 18 | 44 : 651, 70 : 747 |

Two of the new ones (General, Medium) against each other: decided after 29 minutes on plains and quad and after 26 on random;
no winner on islands after 34.

Thinking costs 0.03 to 0.08 ms per tick for two players on average, and 0.23 ms for eight on an 8 km map with
2,900 units. Single ticks took up to 71 ms, but other programs used the whole processor meanwhile, and ticks without any
thinking were as uneven.

Against a player who only stands there it leaves after 9 minutes, arrives in the 11th and has destroyed everything in the 12th.

## Left out

The C# players also do these things, the ones here do not:

- walls with gates, trenches and mine fields around the base;
- submarines, aircraft carriers and paratroopers;
- patrols, fronts, operations planned by phases, and smoke;
- help for an ally with goods or money, and attacks planned together with one;
- giving up when a match is lost (`AiSurrender`);
- learning from what worked earlier in the match (`AiAdaptation`), and scripts for the first minutes (`AiBuildScript`).

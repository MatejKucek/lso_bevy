# Machine: computer players that use every system

| What | Where (`src/sim/machine/`) | C# |
|---|---|---|
| What it knows: its own things, what its side sees, what it remembers | `senses.rs` | `AiPerception` |
| Money, goods, workers, pits, the next building | `economy.rs` | `AiEconomyPlanner`, `AiDirector` |
| Where buildings go | `sites.rs` | `AiPlacementPlanner` |
| What the factories make, own designs | `production.rs`, `power.rs` | `AiForcePlanner` |
| Base defence, scouts, groups, attack and retreat, help for allies | `war.rs` | `AiDefense`, `AiOffense` |
| Repair of damaged vehicles | `repair.rs` | |
| Air strikes, fighters | `air.rs` | `AiAirOps` |
| Warships and landings | `sea.rs` | `AiNavalOps`, `AiTransport` |
| Submarines and the aircraft carrier | `navy.rs` | `AiNavalOps` |
| Paratroopers | `drops.rs` | `AiAirOps` |
| Walls, trenches and mines before the base | `forts.rs` | `AiDefense` |
| Research, offers, rockets, turrets, giving up | `affairs.rs` | `AiDirectorPlanner`, `AiSurrender` |
| Satellites | `orbit.rs` | `AiOrbitalOps` |
| Diplomacy among the states of the world ([world](world.md)) | `envoy.rs` | |
| Levels and characters | `traits.rs` | `AiProfiles` |

It gives the same `Command`s as a player. `Senses` is the only place that looks at things of others, and it takes only
what `Seen`, `Building::noticed` and the vision of its side allow; everything else reads the senses.

## Choosing an opponent

On the first screen every computer player has a level and a character (the last button of its line).

| Level | Thinks every | Workers | |
|---|---|---|---|
| Easy | 3.2 s | 60 | neither trades nor answers what it sees, attacks only when twice as strong, no rockets, half the first warships |
| Medium | 1.6 s | 160 | rockets after 15 minutes |
| Hard | 0.8 s | 260 | four building sites at once, attacks earlier, rockets after 10 minutes |
| Brutal | 0.8 s | 260 | as Hard, and half as much money and people again (`Rules::gift`): the only advantage a player does not have |

| Character | |
|---|---|
| General | a bit of everything |
| Raider | comes early, with less behind it |
| Warden | bunkers, turrets, rockets, and the most walls, trenches and mines; comes late |
| Airman | three times as many aircraft |
| Old | the simple one there was before (`src/sim/base.rs`) |

## How it works

- Each mind does one step of its thinking per tick at most, and the minds take turns (`think` in `mod.rs`).
- Building: every kind has a worth, what it brings each second for what it costs; the best one that can be paid is built.
  Whoever gives or takes goods stands beside a store, because neighbours hand goods on without a carrier.
- Trade: each store buys what the factories next to it lack, and sells what is too much. An island that no truck from
  outside reaches makes its own chips.
- Units: a table of how much each kind hurts each armour, and what it withstands (`power.rs`, fitted to `bench duel`), against
  all it has met and the walls behind them. Every 75 s it draws a design of its own that is better than the catalog. At most
  an eighth of the army's money is for infantry, which only guards the base, a quarter when somebody comes near.
- It attacks the weakest place it knows when it is stronger by its nerve squared, goes back at odds below 0.45, and sends the
  next ones after the first. As long as it has seen no building, it goes and looks where a base may be:
  opposite its own one, or with more than eight places at the nearest of them.
- It expects as many guards at a place as it has met elsewhere, unless the place lay open to it lately (`Mark::seen`).
- Two scouts look for the enemy. Once he is found, the cheapest fast unit goes and looks somewhere else every 75 s, and
  half as often after one that did not come back.
- Whoever comes near the base is met at up to three places by as many as it takes for good odds, the nearest first. If all
  who are free are too few, the nearest groups that are out come back. Nobody goes aboard a ship meanwhile.
- The free ones gather in front of the base. Once a minute it looks whether that is still the right place: the base grows,
  and the enemy may turn out to be on another side. Vehicles that stand about elsewhere go there too. Where the enemy is
  across the sea it stays close to the base, out of the reach of warships.
- From the sixth minute on it has two radar cars. One drives 220 m behind each of the largest groups that are out, so that their
  artillery reaches as far as that of the base they go for; the others wait where everybody gathers.
- Oil and ore (`maps.md`): it reads the same numbers as the colours show. Refineries go where the oil, less for each metre of
  the way and for enemies nearby, is worth the most, up to 1500 m out; a rig where the water is deep and a field below it. Half
  a minute after the start it stakes a pit in the best ground within 1500 m that is at least 1.4 times the usual, and builds
  a mill beside it before most other things. Until that stands the workers dig at home. Without convoys only one refinery far
  out is begun at a time, and gets its goods first: once three of them waited for steel for four minutes, and nothing else was
  built meanwhile.
- In matches with convoys (`works.md`, `raid.rs`): four fast vehicles lie in wait where the enemy's goods come by, from the third
  minute on. It goes where it has seen trucks, between a producer and a factory it knows of, on the way from the best oil
  around him, or to where the trucks of the market must come from the edge of the map. Never within 750 m of a headquarters or
  barracks, and to the side of him that faces its own base only while his army is over here. They drive around the middle of
  the map and stop for nobody on the way, shoot at trucks first, leave when somebody stronger comes, and try up to five places. After each band that did not come back it waits twice as long. Easy sends none, Medium one at a time, Hard and
  Brutal two; a Raider one more, a Warden one less.
- Where an own convoy or truck of the market was shot or is in danger, at least three vehicles go and stay for a minute, if they
  are strong enough. Medium sends one such group, Hard and Brutal two, a Warden one more, Easy none. Nobody goes where
  warships reach, and where the enemy lives across the sea only when somebody has landed.
- While it is attacked its factories get their goods at once, whatever that costs. Without money and income its workers carry them.
- Attack helicopters and planes that find no building weakly guarded enough go for trucks and cargo ships.
- An ally among whose houses more than four tanks' worth of enemies stand gets up to half of those who are free, if they can
  walk there. They come back when it is quiet.
- Vehicles below 60 % of their health go to engineers beside that place. A point of health costs one money, so this is for
  times of plenty: it takes half of what is left above 400 and what is being saved for the next building.
- Aircraft: two fighters go for each enemy aircraft within 3.5 km, and it makes two of them for three aircraft it has met.
  They wait as long as a building site lacks chips, because whoever has the first silo usually wins.
  Heavy bombers come with the research for them (`Perk::HEAVY_AIRFRAMES`); then it builds hangars, the only place where
  they can live.
- Where one cannot walk to the enemy, warships shell what they reach, and an army goes over with cargo ships to the shore
  that is guarded least. Six ships go together, or up to 14 when those are not enough for the place, and up to
  three groups are on their way at once. After one has left it waits until half of its ships are back, but no longer than four
  minutes, and then two are enough: a crossing takes up to seven minutes, and those who land in twos are shot one after the
  other. The first who are ashore wait until most of them are; those who come later follow at once, and whoever no ship has
  taken after two minutes goes home. A lost shipyard is built again before most other things, and from the sixth minute on
  cargo ships come before the army when many wait for them.
- A ship with people on board is never called for the next landing (`idle_ships`). They look for a ship themselves, so it can
  be another one than was meant for them, and a new order ends its trip: three full ships once lay in the harbour for the last
  quarter of an hour.
- For an army on land, ships count only with the guns that reach the shore (`Senses::guards_near`). Hardly anything on land
  hits a ship, so three freighters at the coast once looked like a fight that never ends, and nobody left any more.
- Whoever loses the sea first is locked in for the rest of the match, and with equal fleets that is luck. So an Easy one
  begins with every second warship only (`Fleet::halve` in `scenario.rs`), also against people. And everybody keeps
  the first ships at home until they are stronger than all warships he has met, an Easy one twice as strong, as on land. All
  but an Easy one fight for the harbour with submarines and ships together (`hold_harbour`). Until the sea is its own up to
  45 % of the money for units goes into warships, otherwise 25 %. What it has met of his fleet fades by 5 % a minute only
  (`Planner::rivals`).
- Warships within 1650 m of the base besiege it as long as its own are not clearly stronger (`is_besieged` in `navy.rs`): they
  shell the yard and every truck, and nothing that is made on land for the ground reaches them. Submarines do, for a third of
  the price. So it makes three to six of them then, with the first money and the first goods there are, and neither other
  ships nor more than a few trucks. A new yard goes where those guns do not reach, if there is such a place. Small submarines
  are the ones it has the soonest; where it has heard another submarine near the yard, a large one, which sinks that.
- A submarine it has heard is remembered for a minute. That nobody sees it on the water any more says nothing.
- A cargo ship that is gone near the harbour without an enemy in sight was sunk by a submarine. Then it makes two destroyers
  with depth charges and torpedoes (`hunter`), which search the place for 90 s with everybody else who hears submarines, and
  until that is over no cargo ship is made and no landing leaves (`is_blocked`). Before, the first two submarines of an Easy
  one could sink ninety cargo ships in half an hour. Submarines lie 90 m from where the ships come out, one by one, and that
  decides who is of use there: two such destroyers for 472 each sink two submarines and are lost, while a corvette or a small
  submarine is gone after three seconds and has not hit anybody, however many follow. Once it was 27 corvettes.
- A new pit is 108 m wide, and where that finds no room, 90, 75 or 60 m. An island soon fills up with buildings: once two
  pits were all there ever were, and after 25 minutes nobody brought forth any steel.
- Where no truck from outside gets, such as on an island, nobody sells it steel, and money piles up. So all but an Easy one
  take on up to half as many workers again for idle money (`most_workers`). The larger the base, the more of them carry: of
  160 as many as 126 did, and the pits brought no more after half an hour than after ten minutes.
- What a shipyard has more than it needs counts as goods in store (`in_stores`), because by the water most factories unload
  there. A first factory for vehicles gets its goods before anything that matters less, and is finished first.
- From the fifth minute on it digs in on the side the enemy comes from, once it knows where he is, or in the eighth: an
  arc of short walls with gaps between them 110 m before the place where everybody gathers, trenches behind it, dug and manned
  by people who stand about in the base, and rows of mines before it, laid by two sappers. How many of each follows from
  `Traits::walls`: a General wants 4 walls, 2 trenches and 2 rows, a Warden 8, 4 and 4, a Raider or an Easy one 2, 1 and 1.
  Walls are of sandbags, those of a Warden with steel to spare of concrete. When the enemy turns out to be on another side,
  it draws the line anew there. Where he is across the sea it does not dig in.
- No wall ever closes a way: one can walk around both ends of each. Its own walls are kept apart (`Senses::walls`), so they
  count neither as houses that need carriers and guards nor as strength.
- Where the enemy is across the sea and has ships or a shipyard, it makes two to four submarines. They hunt his ships apart
  from the fleet, and wait in twos before his harbours, or else before his coast, when they see none, unless too much
  there can find them.
- A runway goes only where the factory for planes gets a taxiway to it, and a parking place or hangar only where that runway
  gets one (`Mind::joins`). Before, a base could have a runway that no plane ever reached.
- After 14 minutes, with four planes that strike and an army that has cost ten times as much, it saves for one carrier.
  Its yard gets all goods first until the ship is begun, because so much steel is never left over. The carrier lies off his
  coast, 1.4 km or more from his houses and out of reach of all that is known, and up to eight planes come to live on it.
  Damaged or shot at it goes home.
- With a runway it buys a cargo plane in the ninth minute, an Airman two. Ten to 24 people for each get in and jump beside
  what is worth the most and is not guarded, if somebody has looked at the place in the last two and a half minutes; a scout
  goes and looks if nobody has. Guns against aircraft do not count as guards, but where there are too many of them they come
  down up to 850 m farther away. If there is no such place any more when they are aboard, they wait, and in the end get out
  at home. A third of the people always stays. After a plane is lost it waits five minutes.
- It gives up when a third or less is left of the most houses it has ever had, and that for 45 seconds either five times
  its army stands before what is left, or it has neither an army nor a factory for vehicles nor the money and the workers
  for one. Not in the first six minutes, and not as long as an ally is still there. The players read who is out.
- A rocket goes where the most stands together, and the next one somewhere else as long as the first is on its way.
  Explosions harm only enemies; just the crater has to stay away from its own houses.
- What it has seen of a side fades by half in three minutes, so a rival who has lost much counts as weak. It keeps a peace for
  four minutes at least.

## Measuring

`lso_bevy bench match [minutes] [maps:..] [seeds:..] [a:General] [b:Old] [la:Medium] [lb:Hard] [both] [players:2] [teams:2] [log]` plays
several matches at the same time, each on one thread, and prints a table; `log` tells every two minutes how each side gets on.
`lso_bevy bench crowd <map> [km] [players] [teams] [minutes]` plays one match of up to 64 machines, tells for each minute how
long the ticks took and which part of them the longest, and looks for what must never be, such as units in walls.
`lso_bevy bench duel [money]` lets every kind of land unit fight every other for the same money, and tells how often the
machine knew who wins. `lso_bevy bench balance` tells what each unit is worth, and what the machine believes
([balance](balance.md)).

Everything up to the next heading was measured before prices, ranges and damage were changed.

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

The version of 28 December 2026 (repair, fighters, help for allies, groups that come back) against the one before it, both
General and Medium, seeds 13 and 14 with the places swapped, 40 minutes at most: it won 9, lost 6, and 5 had no end; two
against two on quad it won both. That is too few to be sure. After 14 minutes it had lost fewer units in 11 of the 20.
Most of these matches are decided between the 16th and the 26th minute, when the first rocket takes about 40 buildings at
once, so whoever has a silo first usually wins.

### With the new prices, 28 December 2026

Medium against the old opponent, seeds 11 and 12, 40 minutes at most: it won 6 of 8, lost none, and two had no end.

| Map | Minutes | Units lost, new : old |
|---|---|---|
| plains | 15, 13 | 36 : 658, 7 : 556 |
| quad | 15, 14 | 38 : 642, 23 : 599 |
| strait | 18, - | 51 : 782, 145 : 1620 |
| islands | 30, - | 233 : 1082, 309 : 29 |

Two of the same strength (General, Medium) on plains, quad, strait and random, seeds 1 to 3: all 12 were decided between the
17th and the 36th minute. The winner loses 40 to 370 units, the other one 560 to 1140. On strait the second place won each
time, before the new prices as well. Since the first fleets lie farther apart it is the first place that is better there.

Without radar cars only 2 of the 8 with seeds 1 and 2 came to an end: of 81 vehicles that left, 66 were gone before they saw
anybody, many of them hit by rocket artillery from far away. The base has a radar and they had none, so their own artillery
did not know where to shoot.

### With field works, submarines, carriers and paratroopers, 29 December 2026

Two versions of the same strength should come out even, so wins say little about them. They are compared by what each has at a
given minute: the same map and seed is played twice, with the new version once in either place, and the new one is
compared with the old one in the same place. General and Medium on plains, quad and random, seeds 2, 3 and 6 to 9; the
median of all 36 pairs, new against old:

| Minute | Units that fight | Units destroyed |
|---|---|---|
| 14 | +2 % | +5 % |
| 18 | +1 % | -1 % |

Goods, income, pits and buildings without walls differ by 2 % at most. So on land all this makes it neither stronger nor
weaker in the first 18 minutes. Single matches differ a lot: 9 against 184 units, and 216 against 41.

Across the sea the two have not been compared. A General against an Airman on islands, seeds 5 to 7: in two of the three
the General had a carrier after 21 and 22 minutes, and the third was over after 17.

### Medium against Easy, 30 December 2026

Wins are for levels. General and Medium against a General and Easy, each seed from both places, 35 minutes at most:

| Map, seeds | Medium in the first place | Medium in the second place |
|---|---|---|
| islands, 1 to 12 | 12 of 12, 16 minutes on average | 11 of 12, 21 minutes |
| strait, 1 to 8 | 8 of 8, 12 minutes | 8 of 8, 13 minutes |
| plains, 1 to 3 | 3 of 3, 22 minutes | 3 of 3, 25 minutes |

One on islands (seed 8) had no end, with 485 units against 166 after 34 minutes. Brutal won 6 of 6 on islands and strait
after 10 to 16 minutes.

The first fight at sea in the first four minutes decides how it goes on. The first ships are worth 4,000, and in ten
minutes a Medium one spends less than 2,000 on all its units. So whoever loses that fight is behind for long. While an Easy
one had as many ships as the others, Medium won 37 of those 40 at sea, after 20 minutes on average; one was lost and two
had no end. On strait the first place is better: with two equal ones it won that fight in 20 of 20. Its harbour is nearer
to the middle, so the submarines of the other one come within 1500 m of it, and its fleet comes out as a whole. That of the
other one lies still meanwhile, and only its first ships have somebody in range. On islands the places are even.

These did not help while the fleets were equal, in 20 or 40 whole matches or 48 first fights each: to wait with ships and
submarines until it is stronger (10 of 40 had no end), to let the fleet leave submarines alone that are further away than
900 m (15 of 20 won, 3 lost), to send only those who hit submarines, to follow the track of a torpedo, and an Easy one
whose submarines stay at home (32 of 40 won).

Thinking costs 0.03 to 0.08 ms per tick for two players on average, and 0.23 ms for eight on an 8 km map with
2,900 units. Single ticks took up to 71 ms, but other programs used the whole processor meanwhile, and ticks without any
thinking were as uneven.

Against a player who only stands there it leaves after 9 minutes, arrives in the 11th and has destroyed everything in the 12th.

## Left out

The C# players also do these things, the ones here do not:

- walls that close a line, with gates in them, and men in bunkers;
- patrols, fronts, operations planned by phases, and smoke;
- gifts of goods or money for an ally, and attacks planned together with one;
- learning from what worked earlier in the match (`AiAdaptation`), and scripts for the first minutes (`AiBuildScript`).

# Ships, transports, buildings by the water

Try it: `lso_bevy strait` (a match with the sea between the bases). Pictures: `lso_bevy shot strait|harbour|sea <file>`.
Fight and speed: `lso_bevy bench sea [ships ...]`. Keys: `lso_bevy controls sea`.

## Controls

| Input | What it does |
|---|---|
| Right click on an own ship, truck or IFV | the selected units get in, as many as there are seats |
| O | the same with the nearest own carrier with free seats within 900 m |
| B | carriers go to the mouse and let everybody out; ships go to the shore next to it |
| J | submarines go under water; if all of them are, they come up |

Everything else works as on land: move, attack-move, stop, attack, groups, rally points, and G for cargo ships.

## What works

- The sea is a second navigation map (`Sea`) on the same grid: water deeper than 0.6 m. Buildings in the water
  block it; pits do not fill with water. On a map without water it is empty, and its threads start only when the
  first ship needs a way.
- Ships go bow first with their turn rate, slow down to turn, dodge each other (sampled directions, more to the
  right when they meet head-on), and are pushed apart as long ovals. They stop exactly where they were sent.
- Submarines leave the yard under water. There only sonar finds them, only torpedoes and depth charges hit them.
- A torpedo runs aground where the water ends, so nobody fires one at a ship behind an island (`rounds::swims`); whoever is
  to attack it sails around.
- Shipyard: on the shore, turned to the water; its ground is a square of 60 m for that. It also is a small
  harbour: it takes surplus from ships and hands out material for rigs.
- Oil rig: in the water; 1 oil every 4 ticks, ten times a refinery. Cargo ships fetch it.
- New ships start on the water side of the yard and gather at its rally point, if that is in the same water.
- Seats: a person 1, vehicles 10 to 15. Vehicles only ride on surface ships. Whoever is aboard is neither seen
  nor hit, and dies with the carrier. Who does not fit walks along.
- The machine builds shipyards, warships, submarines and a carrier, and lands troops: `machine.md`.

`transport::set_down` puts a passenger anywhere at any height, for helicopters and paratroops.

## Left out compared with the original

- Amphibious bodies: the original has the rules, but no factory builds one.
- Transports hold 60 seats at most, counted in people, instead of 24 slots.
- Waves and wakes.

As in the original: land units never call a ship by themselves when they are sent to another island, submarines
fire without coming up, guns do no harm to a submarine at the surface, and the depth of the water does not matter
to big ships.

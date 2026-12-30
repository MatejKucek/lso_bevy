# Air

C#: `Air*.cs`, `AircraftSystem`, `RunwayField`, `Parachute.cs`, `CarrierDeck.cs`. Here: `sim/air.rs` (flying and
attacking), `sim/airfield.rs` (runways, taxiways, places to live, decks), `sim/para.rs` (men who jump),
`sim/frame.rs` (turned rectangles), `game/flight.rs` (keys and texts), `render/paving.rs` (runways and taxiways).
Who rides in what is `sim/transport.rs`, who carries goods is `sim/work.rs`.

## Controls

| | |
|---|---|
| right click, Q, X | go, attack-move, stop, as for everybody; planes circle over the place, helicopters land there |
| right click on an enemy in the air | attack it (it is hit where it is seen, not where its shadow is) |
| H | fly home, land and stay |
| right click on an own parking place, hangar, runway or carrier | live there from now on |
| L | altitude: 30, 140, 265, 500 m |
| O, or right click on it | men get in: a helicopter in the air or over water comes to them, a plane meets them where it lives |
| B, then a click | the men in the chosen planes jump there; a helicopter lands there, or on the nearest land, and lets them out |
| drag while placing a building, or Ctrl and the wheel | turns it, freely or by 15° |

`lso_bevy air [aircraft]` lets two airfields fight each other. `lso_bevy bench air <aircraft>`,
`lso_bevy shot air|raid|drop <file>`.

## What works

- Planes never stop in the air: they fly at their speed, slower in tight turns, bank, follow the land and circle.
  Helicopters and drones turn on the spot, stop exactly where they were sent, and land there.
- An airfield is a runway with parking places, hangars and aerial factories within 220 m. Taxiways appear by
  themselves; the preview shows them. Bombers need a hangar. The ground is levelled, up to 12 m of earth.
- A factory only makes a plane if a place for it is free. The plane rolls there, or takes off at once if the
  rally point is somewhere else.
- One direction for everybody on a runway, starts and landings take turns. On a taxiway whoever has farther to go
  waits behind the others, so there is always one who moves.
- Attacks: guns and rockets in a low pass and again from the other side, glide bombs from as far as the altitude
  allows (3.5 m per metre), missiles from their range and away, bombs from above the target.
- Ammunition per weapon. Who has none left flies home, gets new (as many seconds per weapon as it takes to build) and
  goes on with his order. Helicopters also get it beside a parking place, a hangar or a factory.
- Kinds of ammunition and ICBMs of bombers: see `arms.md`.
- Loiter drones are gone when they have fired.
- Cargo helicopters and cargo drones carry goods like trucks do, but to and from every place: to islands, and to rigs,
  where they take the load with a winch. G sends them back to work after an order.
- Carriers: eight places on the deck, which moves. The deck goes down with everybody on it.
- Paratroopers jump in a line over the place and walk to it. On the way down only anti-air weapons hit them.

## Simpler than in the original, or left out

- No taxiway tool, no crossings to give way at, no taxiing from one runway to another: planes fly there.
- One circuit per runway instead of several approaches; no emergency landings, no fuel (as asked).
- Helicopters attack from a hover instead of in passes.
- No doors that open, no spinning rotors.
- Cargo planes carry men, but no goods.
- How the machine uses carriers and paratroopers: `machine.md`.

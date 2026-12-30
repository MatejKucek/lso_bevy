# World: 64 states with diplomacy

    lso_bevy world                       choose a state on the map, then start
    lso_bevy world Poland                starts at once; "south korea", usa, uk and uae work too
    lso_bevy bench world [minutes] [km]  all 64 played by the machine, minute by minute
    lso_bevy shot states|world|trade <file.png> [seconds]

It is also on the first screen: "The world, with diplomacy".

| What | Where |
|---|---|
| The states: place, tier, bloc, old rivalries, what they sell | `src/sim/states.rs` |
| What they think of each other, tension, threats, requests, who joins a war | `src/sim/nation/regard.rs` |
| Trade between them, and what carries it | `src/sim/works/barter.rs` |
| How the machine deals with the others | `src/sim/machine/envoy.rs` |
| Choosing a state | `src/game/atlas.rs` |
| The sheet of the world (U) | `src/game/world.rs` |

`Regards` and `Barter` are resources that only this match has. In every other one they are missing, and nothing of this
runs.

## How it plays

- Everybody begins at peace. No machine declares war before minute 12; until then there is time for research, trade,
  friends and walls. There is no victory, only an end when the player has lost.
- **Tiers**: 8 great powers, the rest middle and small. A tier decides money, people, the first army, the most units and
  the income (`Tier::start`).
- **Attitude**: one number for each pair, from -100 to 100. It goes slowly where their nature takes it (blocs,
  rivalries, neighbours), higher with trade and a common enemy. Below -25 they do not trade, from about 40 on one can
  become allies.
- **Tension** of the whole world, 0 to 100 %: threats, refused demands, incidents at borders and wars raise it, and it
  falls again by itself. The higher it is, the less hate it takes for a war.
- **What one can do** (U, then a state):
  - Give money or send goods: they like you better. A second gift soon after the first counts less.
  - Demand money: whoever fears you pays. A refusal is a reason for war.
  - Threaten: the weak give way and do not attack for eight minutes; the others have a reason for war against you.
  - Swap or buy research.
  - Offer peace or an alliance, declare war. Allies of the one who is attacked join him. The player is asked, and
    loses the ally if he does not come within 90 seconds.
  - War without a reason costs the good opinion of everybody.
- **Fear** is the power of the one, weaker with distance, against that of the other with his allies.
- **Trade**: no trucks from beyond the map, and people are not for sale. Whoever wants something gets it from the
  cheapest nation that has too much of it and is no worse than tense with him. Within 7 km by land it comes by truck, up to
  10 km by helicopter, else by plane. The carriers are real and can be shot. The buyer pays at once, the seller has the money
  on arrival; what never arrives is paid back. Prices follow what is wanted and offered in the whole world.
- The player says on the market sheet (M) what he wants or offers. It stands for 90 seconds; the levels of his stores
  work as always.
- **The machine** keeps a quarter of the units it may have while nobody near is a danger, and builds, researches and trades
  with the rest. The worse it gets with a neighbour, the more goes into the army, and into walls and turrets on that side.
  It asks the enemies of its enemy for alliances, gives to those it fears, and makes peace when it is losing or tired.

## Left out

- A way to win, on purpose for now.
- Treaties with terms, borders one may not cross, spies, trade routes one chooses.
- Ships do not carry trade.

# Special weapons

`lso_bevy arms` starts a small battle that uses most of them; `lso_bevy shot arms <file> [seconds]` takes a picture of it.
`lso_bevy controls` tries the keys and one of the buttons.

## Controls

The same is on the order buttons at the bottom; only what the chosen units can do is shown. The buttons for stance and
ammunition say what is set. The line about the selection counts experienced units.

| Key | |
|---|---|
| F | next stance: fire at will, only return fire, no fire, ambush |
| Y | next kind of ammunition |
| C | hold position |
| Ctrl+F | attack ground: click a place, or drag a circle |
| Ctrl+R | sappers lay a row of mines: drag a line |
| Ctrl+K | clear mines: sappers go there; others shoot at a known mine |
| I | launch an ICBM: click its target, no units need to be chosen |

## What works

- Ammunition: howitzer (cluster, smoke, precision, thermobaric), tank gun (HE), naval gun (AP), rocket artillery (cluster,
  smoke), mortar (smoke), bombs and glide bombs (thermobaric, bunker buster, EMP), cruise missile (EMP). Changing it takes
  as long as reloading.
- Cluster shells split into 8. Smoke blocks sight, radar and direct fire and makes missiles lose their target. An EMP
  switches radars and jammers off for 30 s and stops land vehicles, those of its owner as well.
- Howitzers, rocket artillery, mortars, grenades and rocket pods shell a place or a circle until another order; they drive
  there first if it is out of reach, ships sail there. As in the C# version nobody backs off: a mortar closer than 100 m does not fire.
- Missile defence: AA sites and ships launch interceptors, of which 75 % hit; fast guns (machine gun, autocannon, sentry gun)
  shoot at missiles within half their range, and 25 % of the shots hit. The small missiles for infantry, against tanks and
  between aircraft are too small and too fast for both. Of the shots at an ICBM 5 to 65 % hit, depending on its speed; it then
  goes off where it is.
- Tanks shoot down one missile every 20 s. IFVs and autonomous vehicles hide in smoke every 30 s. Aircraft with flares drop
  them against heat seekers.
- Mines: hidden from others until a sapper comes within 80 m; go off under enemies that move; explosions clear them.
- ICBMs from silos, vehicles, ships and bombers: the nearest one that is ready and at least 3 km away is used. Everybody is
  warned with the time and place of the impact. Bombers launch only in the air, and get a new one at home; all others have the
  next one after three minutes. Crater of 90 m, 14 m deep.
- Experience: ranks at 10, 30 and 70 points give health, accuracy, smaller spread and evasion. Golden balls show the rank.
- Aircraft load ammunition as well; range, rounds left and damage are those of what is loaded (`air.rs`, `Gun.rounds`).
- Experience, stance and ammunition stay with those who ride in a transport. Engineers heal veterans to their full health.
- What a nation has researched counts for everything here: damage of mines (as good as the sapper was when he laid
  them) and ICBMs, full health of veterans on top of it. Mines, revenge and interceptors leave everybody alone with whom
  there is peace.
- People in ambush who have not moved for 2 s cannot be seen from more than 50 m, until they fire.
- Explosions, smoke, trails, flares and burnt ground are soft pictures drawn with one draw call (`render/puffs.rs`).

## Different from the C# version, or left out

- Ammunition is changed at once, not in a depot, and nobody runs out of shells.
- Who has active protection or smoke dischargers follows from the chassis; there they are modules of own designs.
- An EMP stops land vehicles, too, but neither ships nor aircraft; those only lose radar and jammer. Mines of the C# version need an engineer; here the infantry with mines does it all.
- Interceptors aim ahead properly, and none is wasted on an ICBM that is still climbing.
- No cruise missile fits a stock unit yet, so its rounds are not to be had. EMP comes from bombs.
- Orbital weapons are in `orbital.md`. No damage from fallout. Of all this the machine uses rockets, mines,
  missile defence and turrets.

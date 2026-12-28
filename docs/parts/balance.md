# Balance

What a unit can do follows from reality: how far a weapon reaches, how much it harms, how often it fires, how fast something
drives. None of that is changed to make the game fair. **Only prices are**, and build times follow from them.

| What | Where |
|---|---|
| Range, damage, reload, radius, price of a weapon | `src/sim/weapons.rs`, other ammunition in `ammo.rs` |
| Price, build time, speed, sight of a chassis | `src/sim/units.rs` |
| Price of radar, sonar, jammer, flares, crane | `src/sim/designs.rs` (`Module::price`) |
| Buildings | `src/sim/buildings.rs` |
| What each of them is worth in battle | `src/balance.rs`, `lso_bevy bench balance` |
| What the machine takes them to be worth | `src/sim/machine/power.rs`, `lso_bevy bench duel` |

A unit costs what its chassis, its weapons and its equipment cost together. *Value* below is all of that in money: a steel is
worth 8, an oil 9, a chip 20, a person 7.

## Ranges

A map is 4 km wide, but a rifle reaches 400 m and an anti-ship missile 130 km. So all ranges are shortened by the same law,
which keeps their order:

    range here = 27.3 × (real range in metres) ^ 0.4

| Weapon | Real | Here | Before |
|---|---|---|---|
| Rifle | 400 m | 300 | 280 |
| Sniper rifle | 1.5 km | 510 | 700 |
| Machine gun | 1.1 km | 450 | 450 |
| Autocannon | 2.5 km | 620 | 450 |
| Tank cannon | 3.4 km | 700 | 700 |
| Anti-tank missile | 4 km | 750 | 700 |
| Shoulder missile | 4.8 km | 810 | 700 |
| Mortar | 5.6 km | 860 | 700 |
| Torpedo | 11 to 38 km | 1300 | 900 |
| Naval gun | 22 km | 1500 | 900 |
| Howitzer | 24 km | 1550 | 1400 |
| Anti-air missile | 30 km | 1700 | 1400 |
| Rocket artillery | 75 km | 2400 | 2200 |
| Anti-ship missile | 130 km | 3000 | 2400 |

Radars follow the same law: 2500 on the ground and at sea, 2000 in the nose of an aircraft.

## Damage

Chosen by how many hits something takes in reality:

- a tank: two hits of a tank cannon, one of an anti-tank missile, none of a rifle that matter;
- a car or an IFV: one hit of either, a few seconds of autocannon;
- an aircraft: one large missile, two shoulder missiles; a heavy bomber two or three;
- a corvette: one anti-ship missile or torpedo; a destroyer two, a battleship four, a carrier five.

In return such weapons load for 6 to 20 seconds, and rocket artillery for a minute. Before, a tank cannon fired every two
seconds and needed eight hits for a tank.

An explosion is as wide as its shell is large: 12 m for a 40 mm grenade, 15 m for a small rocket, 30 m for a mortar, 45 m for
155 mm, 60 m for a cruise missile. Before it was 40 m for every shell and bomb, which made grenades and rocket pods the best
weapons.

Guns and interceptors can shoot down large missiles only, and do not always hit ([arms](arms.md)). Before, every machine gun
stopped every anti-tank missile that came close.

## Prices

1. **Start**: what it costs in reality, by the same kind of law, so that a carrier is not a thousand times as dear as a tank:
   value ≈ 260 × (real cost / 9 million $) ^ 0.4.
2. **Then** `bench balance` tells what it is worth in battle, and the price moves there. A few rounds of this were enough.
3. **Build time**: a chassis takes 0.2 × value ^ 0.73 seconds, a weapon 0.11 × value ^ 0.73.

People, radar cars, transports and recon planes are worth more or less than a battle shows, so their price stays near reality.

| Unit | Money | People | Steel, oil, chips | Value | Seconds |
|---|---|---|---|---|---|
| Rifleman | 15 | 1 | 1, 0, 0 | 30 | 4 |
| Anti-tank | 68 | 1 | 4, 0, 1 | 127 | 6.5 |
| Scout car | 80 | 1 | 8, 1, 1 | 180 | 8.5 |
| IFV | 159 | 3 | 15, 3, 2 | 367 | 15 |
| Howitzer | 147 | 3 | 21, 5, 0 | 381 | 16.5 |
| Rocket artillery | 179 | 3 | 19, 7, 1 | 435 | 15.5 |
| Jet | 235 | 1 | 12, 16, 7 | 622 | 23.5 |
| Helicopter | 316 | 2 | 16, 7, 6 | 641 | 24.5 |
| Anti-air vehicle | 243 | 3 | 22, 11, 6 | 659 | 22 |
| Tank | 289 | 3 | 36, 5, 1 | 663 | 22 |
| Destroyer | 601 | 12 | 60, 11, 9 | 1444 | 39.5 |
| Stealth bomber | 605 | 2 | 40, 46, 15 | 1653 | 47 |
| Battleship | 842 | 25 | 97, 21, 10 | 2182 | 58 |
| Carrier | 771 | 40 | 111, 38, 10 | 2481 | 65 |

`lso_bevy bench balance prices` lists all of them.

A tank costs a little more than a simple jet, which is not so in reality. Its gun was worth 1.7 to 2 times its price in three
measurements, on cars and IFVs as well, so the gun went from 230 to 350.

A country makes some thirty times as much steel or oil as chips, so chips are kept few: with more of them in every bill the
machine never had enough left for a silo.

A factory keeps a third more of each good than the dearest thing it was told to make takes (`Building::wants`). Carriers
only come when a quarter is missing, so with less it would wait for ever for the last few tons of steel.

A missile silo costs about as much as one and a half tanks. It takes 25 seconds instead of 4 to build and three minutes
instead of one for the next rocket. In reality it would be far dearer; at twice the price the machine never built one.

## How the worth is measured

`lso_bevy bench balance [words ...] [battles:600] [dice:1] [gap:2600]` lets a few hundred pairs of random armies fight, on
land, on land with airfields, and at sea. About half of each army is the usual mix, the rest are up to three kinds out of the
whole catalog.
Then it seeks the worth of each kind with which the sums of both armies explain best how all the battles ended. 800 battles
take two and a half minutes on 16 threads.

For each kind it prints its price, its worth, one divided by the other, the error of that, and what the machine believes. Then
the same for each chassis and each weapon alone. A ratio of 1 is fair, above it is too cheap.

What to know before changing a price because of it:

- One run is not enough. The error is 15 to 40 % for most of what is in every army and up to 65 % for the rest. Only what
  several runs with other `dice` agree on is real.
- Worth is relative: if tanks get better, everything else gets worse.
- It shows battles of 140 seconds at most. That an aircraft is anywhere within a minute, that a howitzer destroys a base nobody
  defends, and that a carrier is an airfield is not in it. Those may well stay below 1.

With `gap:2600` there are only battles on land that begin so far apart, as when one attacks the base of the other. 300 of them
(`dice:9`) changed little: rocket artillery is worth 0.7 of its price there, the howitzer 0.7, a radar car 1.7 and the tank
1.3 times. Rocket artillery hits most in matches because the machine makes so much of it.

`lso_bevy bench duel` is the other view: one kind against one other for the same money. There, some always lose. That is as it
should be, as long as each has somebody it wins against.

## State of 28 December 2026

700 battles, `dice:8`: 173 of 179 kinds are worth between half and twice their price, 140 between two thirds and one and a
half times. The others, with the error of one run beside them:

| Unit | Worth / price | Error | |
|---|---|---|---|
| Radar car | 2.62 | 18 % | sees for all others; left near its real price |
| Car with autocannon | 2.18 | 24 % | 1.0 to 1.9 in other runs |
| Anti-air vehicle | 2.16 | 20 % | 2.05 in another run |
| Carrier | 0.48 | 48 % | that it is an airfield is not measured |
| Medium infantry, rifle | 0.45 | 61 % | |
| Stealth bomber, strike | 0.36 | 64 % | 0.39 in another run |

The tank is at 1.5, its gun as well.

In duels for the same money a tank with rocket artillery wins most, infantry with rifles loses most. The machine says
beforehand who wins 319 of 361 duels. It makes no tank guns of its own accord, so their price changes nothing in its matches.

Two machines of the same strength come to an end in all of 12 matches, since armies take a radar car along
([machine](machine.md)).

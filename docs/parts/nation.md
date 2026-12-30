# Nation: research, regimes, war and peace, gifts

Code: `src/sim/nation/` (`perks` the table, `powers` the multipliers, `science` labs and research, `relations`
offers and the machine's answers, `gifts` trucks), `src/game/nation.rs` (both sheets, news). Everything a player can
order is one `nation::Job`, sent as `Command::Nation(job)`; the machine sends the same. Look at it with
`lso_bevy shot research|players <file> [seconds]`.

In the match of the world there is more to it: [world](world.md).

## Controls

- N, or the button at the top: research. A click on a step puts it into the plan, and before it whatever it needs; a
  right click takes it out again, with all that needs it. What was paid for the current one comes back.
- U, or the button at the top: players. War, Peace, Alliance say how one wants to stand with somebody; Accept and
  Refuse show when he has offered something. To the right the gifts for allies.
- Esc closes the sheet. Both are in the help (F1).

## What works

- **Science**: workers bring chips to the research labs; a store always keeps 30 for others. A lab makes 6 science
  of one chip in 10 s. Everybody starts with 60, enough for a first step.
- **Research**: all 66 perks of the original with their names, prices, times, requirements and the pairs of which
  only one can be had. One at a time, paid when it begins, the rest waits in the plan.
- **Regimes**: each step moves the nation on the compass (capitalism left, communism right, dictatorship up,
  anarchy down). The farther it is from the middle, the more it has of its regime's bonuses, and of those that hold only on
  its own land.
- **Effects**: `Powers` has a factor for each owner and class of units (speed, damage, range, rate of fire, health,
  view, stealth), twice: anywhere and on own land; and one for each owner for income, goods, prices, production and
  research time, loads, buildings, missiles. It is made anew only when something has been researched. As long as
  nobody has, systems ask one question (`any`) and get 1.
- Health is raised for everybody who is already there, too; each keeps his share of it.
- **Locks**: heavy fighters and bombers, armoured attack planes, stealth planes and strategic recon need their perk;
  launch pads need the orbital program. For the space programme: `Nations::may_launch(owner)`, and
  `powers.of(owner, Stat::Orbital)` is the factor of Orbital supremacy.
- **War and peace**: war begins at once for both. Peace and alliances are offers that stand for a minute; if both offer the
  same, it holds at once. Allies share what they see, repair each other, open gates for each other and do not
  shoot at each other; whoever is after a target lets go of it when it is no enemy any more.
- **The machine** answers after 2.5 s: peace if it is clearly weaker or has somebody worse to fight, an alliance if
  there is a common enemy who is a danger. Every two minutes a weak one asks the weakest of its enemies for an
  alliance against the strongest. It builds a lab and researches, each owner in the direction of one regime.
- **Gifts** only for allies: money and people at once, goods by a truck of 20 from the fullest own store to the
  nearest one of the ally, a trade depot first. It turns round if the alliance ends or the store falls.
- **Victory**: a match ends when all that are left are allies. Peace alone is not a victory; a machine that has only
  such neighbours left declares war on the strongest.
- 64 players: all bits of owners fit into a `u64` (`Owners`); there are 64 colours and start places (tested with eight
  players in pairs and 64 in eight teams).

- Nobody has researched: `bench clash 100000 repeatable` counts exactly as `main` does with four empty resources
  added. Without those it differs a little, because Bevy keeps resources as entities, so new ones shift the ids of
  all units, and reloading and looking around are staggered by id.

## Left out, compared with C#

- The machine weighing perks by its economy and army; each character has a list of its own.
- Missile guidance does not make flares worse, only turns better.
- Speed on the ground, at take-off and on the approach of aircraft is always the usual one.

## Different from C#

- There the research lab does nothing and stores turn chips into science by themselves.
- There every change of relations holds at once without asking, and the machine only allies with other machines.
- Stealth: radar and sonar reach less far, as in the original. Eyes see whole areas here and not single units, so a hidden
  unit is overlooked for a share of the time, in turns of 2 s, unless it has a target itself.
- Prices given back for a demolished building are those of today.

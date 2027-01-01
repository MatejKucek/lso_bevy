# Recordings: does a match go the same way everywhere?

    lso_bevy record <file> [map ...]       play as always, and write down how the match goes
    lso_bevy bench record <file> [map|states] [km] [players] [minutes] [seed:7] [threads:14] [nav:4]
    lso_bevy bench replay <file> [threads:14] [nav:4] [until:tick] [nudge:tick]

| What | Where |
|---|---|
| Sums over the exact state, one for each part of it | `src/sim/sums.rs` |
| The file, writing it and playing it again | `src/sim/record.rs` |
| The two commands, and the monkey that gives orders at random | `src/replay.rs` |
| Sines, powers and angles that are the same everywhere | `src/same.rs` |

Multiplayer in which only orders go over the network needs every machine to work out the same match, bit by bit. This
is how to find out whether they do, before there is any network.

## Trying it on two machines

1. Copy the same `lso_bevy.exe` to both; another build may play another match, and `replay` says so if it is one.
2. On the first: `lso_bevy bench record match.txt plains 4 4 10`, or play one with `lso_bevy record match.txt`.
3. Copy `match.txt` to the second, and there: `lso_bevy bench replay match.txt`.
4. It says "the same after each of … ticks", or names the first tick after which something differs and the parts it is in, and
   writes the state into `match.txt.<tick>.txt`.
5. On the first, `lso_bevy bench replay match.txt until:<tick>` writes the same file. In both, a line with `==` begins each part
   with its sum. Below the first of these that differs, the first other line that differs is the unit, building or resource to
   look at. Land, ways and vision have only the sum. If one of theirs differs, too, it may well be where it began.

With `states` instead of a map it is the world of the 64 states, with what only that has: regard, threats and barter.

It ends with 0 if all is the same, 1 if not and 2 if it cannot be tried. What `shot`, `controls` and `showcase` show cannot be recorded: they change the
match by hand.

## How it works

- The file holds how the match begins, the orders from outside with their ticks, and the sums. Computer players are not in
  it: they do the same again.
- A match that is recorded waits for its routes (`Settings::repeatable`), as one over the network would have to.
- Every bit of a number counts. `serde` goes through the state, so a new field is looked at without anybody thinking of it.
  The few types that are written by hand do not compile with a field they do not name.
- A test fails if something in a match has a component that is neither looked at there nor left out on purpose. It knows only
  what the matches of the test have.
- Land, ways and vision are large, so each is only looked at every 5 s, in turns. If one of them differs first, the tick is
  too late, and the part that is named may be one that has followed. `replay` says when they were last the same.
- The number of an own design (`UnitKind`) depends on what the program has seen before, and the place of a route is only one in
  a table. Neither says anything about the match, so the design itself is written, and the place is not.
- `nudge:<tick>` moves one unit by the smallest step there is, to see that it is noticed.

## What it does not tell

- That two machines agree which have not both played it. Another processor or Windows can always
  bring something new. The first try did: `powf` of the system gave an AMD machine another last bit after 20 ticks. Since
  then the simulation takes sines, powers and angles from `src/same.rs`, and a test finds whoever asks the system.
- Whether orders arrive in the same tick everywhere: that is up to the network, which is not there yet.
- The monkey gives orders of every kind but surrender, but in a match in which it plays badly: many come to nothing.

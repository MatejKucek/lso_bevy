# Command: groups, fronts, operations, layouts, own designs, ferries

| What | Where | C# |
|---|---|---|
| Groups that keep together, count and take in new units | `src/sim/groups.rs`, `src/game/groups.rs` | `BattleGroups`, `BattleGroupSystem`, `GroupBarController` |
| Fronts | `src/sim/fronts.rs`, `src/game/lines.rs` | `Fronts` |
| Operations | `src/sim/operations.rs`, `src/game/operations.rs` | `Operations`, `OperationSystem`, `OperationBar*` |
| Going by transport, carriers of a factory | `src/sim/ferry.rs`, `src/game/ferries.rs` | `Ferry`, `RallyFerry`, `FerrySystem` |
| Layouts of several buildings | `src/sim/layouts.rs`, `src/game/layouts.rs` | `Blueprints`, `BlueprintSystem` |
| Own designs | `src/sim/designs.rs`, `src/game/designer.rs` | `UnitDesign*`, `LoadoutPicker` |
| Factories that make one kind | `Building::only` in `src/sim/mod.rs` | `FactoryLines` |

## Controls

| Input | Does |
|---|---|
| Ctrl+digit, Shift+digit, digit | make a group, add to it, choose it (twice: show it) |
| T (As one) | the chosen group goes at the pace of its slowest and arrives together, or not |
| Factory chosen, then Ctrl+digit or right click on a group | its new units join that group; again: rally point |
| Ctrl+Z (Front) | hold a line: drag the line, or click its corners and end it with a right click |
| Ctrl+Q (Plan) | an operation: click where the group gathers, the places it passes and the goal; right click ends it. The next group's arrow joins the same operation. GO, Same time, Recall and X are in the list on the left |
| Ctrl+T (Ferry) | go by transport: click the place. Trucks or helicopters on an own factory: they take what it makes to its rally point |
| Space, 4 | layouts: click places one, a drag or Ctrl+wheel turns it, a right click on the card takes the last one back |
| Tab, N | unit designer: hull, weapons in the order of its slots, equipment, a name, Space saves. Saved units are in the second row of the panel, and B changes one |
| Factory chosen, Tab, Shift+X, then a unit | the factory makes only that; Shift+X again: everything |

Pictures: `lso_bevy shot command|designs|designer|soldier|warship|fighter|bomber <file>`; `lso_bevy controls` plays through all of this.

## How it works

- A group's pace lies in `Route` and goes with it: any new order lifts it. Those who are nearer to the goal go
  slower, down to half the pace, so that the last ones arrive with the others.
- New units follow their group until they have caught up, then get its goal, or a post in its front.
- A front gives every unit a post of its own. Full ranks stay as they are; a gap is filled by the nearest one from
  the last rank, and only the last rank spreads out anew. At most every 1.5 s.
- An operation measures each group's way with the path finder. Groups with a shorter way leave later. A group goes on
  when 60 % are at a place; it is ready to start when 80 % have gathered. A group that gets another order leaves it.
- A layout puts up one building per tick when there is money and people for it, in its order. A blocked one is tried
  up to 48 m around its place, three more times 5 s apart, and then given up.
- An own design is a `UnitKind` like any other. Kinds after the catalog lie in a list that only grows, so looking one
  up needs no lock; equal designs are the same kind. Price, build time, mass and speed come from the same function as
  those of the catalog.
- A ferry takes the free carrier that gets there first: trucks where both ends are joined by land, ships where both
  are near water, helicopters everywhere. It waits 45 s at most, drives back, and comes again for the others.
- Without groups, fronts, operations, layouts or ferries each of these systems returns at once.

| Average ms per tick, 50 000 riflemen on flat land | |
|---|---|
| on their way without a group | 11.4 |
| as one group, "as one" | 13.2 |
| on a front of 1.5 km, 500 of them die every 10 s | 14.9 |
| waiting for 300 trucks | 14.2 |

## Left out

- Fronts along a border, and one line shared by several groups.
- Repeated patrols of a group and replacing its losses from other groups.
- Parachute drops as a kind of ferry order (B and a click still drop men).
- Equipment that has no effect in this version yet: chaff, smoke launchers, active protection, towed decoys, radar
  warners. Weapons are offered only on bodies from which they can be used; the original offers all everywhere.
- Changing the weapons of units that exist, saving designs beyond the match.
- The machine uses groups, ferries and designs of its own, but neither fronts, operations nor templates.

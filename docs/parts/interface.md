# Interface: orders, groups, match

| What | Where | C# |
|---|---|---|
| One place after the other, patrol, guard, line | `src/sim/plans.rs`, `orders.rs` | `OrderQueue`, `Patrols`, `MoveGesture` |
| Who is out, who has won, giving up, match setup | `src/sim/outcome.rs` | `Surrender`, `MatchConfig` |
| Speed ladder ×0.1 … ×10 | `src/sim/runner.rs` | `GameSpeed` |
| Buttons, tips | `src/game/ui.rs` | — |
| One table of keys, help on F1 | `src/game/keys.rs` | `Hotkeys`, `HotkeyHelpController` |
| Groups, kinds in the selection, order buttons, clock | `src/game/bar.rs` | `GroupBarController`, `AbilityBar*` |
| News with jump and marks on the map | `src/game/alerts.rs` | `UiAlerts`, `AlertFeed` |
| First screen, menu, settings, end with table and graph | `src/game/menu.rs` | `FrontEnd/*`, `MatchMenuController` |

- A group moves on to its next place as soon as its middle one is there; those more than 120 m behind go to every
  place on their own. The original sends each unit on by itself.
- Only units with such an order are in `Plans`; without any, the system returns at once.
- A side is out when its last building (walls do not count) is gone, or when it gives up. Armies without a base
  fight to the last unit. The original has no rule for this apart from giving up.
- Weaker opponents think less often; only on the level Brutal they get half as much money and people again.

Not ported: named operations with several groups and a common start, border patrols, automatic replacement of
losses in a patrol, saving the settings.

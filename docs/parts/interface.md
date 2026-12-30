# Interface: orders, groups, match

| What | Where | C# |
|---|---|---|
| One place after the other, patrol, guard, line | `src/sim/plans.rs`, `orders.rs` | `OrderQueue`, `Patrols`, `MoveGesture` |
| Who is out, who has won, giving up, match setup | `src/sim/outcome.rs` | `Surrender`, `MatchConfig` |
| Speed ladder ×0.1 … ×10 | `src/sim/runner.rs` | `GameSpeed` |
| Look of everything: plates, icons, buttons, tips | `src/game/ui.rs`, `assets/hud/icons.png`, the metals and the shape of all buttons beside it (from `tools/metal.js`, `buttons.js`, `discs.js`) | — |
| One table of keys, help on F1 | `src/game/keys.rs` | `Hotkeys`, `HotkeyHelpController` |
| Goods in the lowest row, clock, hint beside the mouse, numbers on Ctrl+F1 | `src/game/hud.rs` | `HudTopBarLayout` |
| Selection and orders at the lower right | `src/game/bar.rs` | `AbilityBar*` |
| Groups at the upper left | `src/game/groups.rs` | `GroupBarController` |
| News with jump and marks on the map | `src/game/alerts.rs` | `UiAlerts`, `AlertFeed` |
| Production (Tab) and construction (Space) | `src/game/panel.rs` | `BuildBar*`, `ProductionUiRenderSystem` |
| Ready-made units, the first row of production | `src/game/presets.rs` | — |
| Unit designer, for the row of own units | `src/game/designer.rs` | — |
| Pictures of units, painted on a thread of their own | `src/render/portrait.rs`, `src/game/gallery.rs` | — |
| Choosing a state of the world, and dealing with the others | `src/game/atlas.rs`, `world.rs` | — |
| First screen, menu, settings, end with table and graph | `src/game/menu.rs` | `FrontEnd/*`, `MatchMenuController` |

- Units are ordered in two steps: a letter takes one (`Q`…`T` ready-made, `A`…`G` own, each with Shift for the
  next five), `Z X C V` order 1, 2, 5 or 20 of it. `N` makes a new one, `B` changes it. A price that cannot be
  paid is red and has the icon of the missing good below it; such an order waits in the queue.
- A design may have more weapons listed than its hull has slots: the first that fit count. Six slots are the most.
- Look of a match: one olive metal, one shape of button. `Skin::Key` is filled with amber while it is chosen,
  `Skin::Switch` (pages, panels, layers) only gets a lamp along its lower edge. Amber means chosen and nothing else,
  red means that something goes wrong. The key of a button stands at its upper left. Texts have one of four sizes
  (`ui::SMALL` to `HUGE`). Menu, research and designer keep their flat buttons and rougher metal.
  `ui::skin` makes the picture of a button once for each size: `NodeImageMode::Sliced` on every button cost about
  0.3 ms a frame.
- The lowest row in the middle never moves: goods with what comes in and what finds room, workers without work, and
  the buttons of the two panels, which open above it. The row of own units is there once there is one.
- Panels are laid out for 1920 x 1080; in a smaller window `menu::fit` shrinks them, or they would lie on each other.
- Buttons say what they stand for (`ui::Press`); once a frame `ui::dress` gives them their looks and `ui::ink` the
  colour of the words on them.
- Pictures in the designer come from a small rasterizer and not from the graphics card, so they need no camera or
  scene of their own. Soldiers have no models of what they carry; it is put together from boxes and tubes there.
- A group moves on to its next place as soon as its middle one is there; those more than 120 m behind go to every
  place on their own. The original sends each unit on by itself.
- Only units with such an order are in `Plans`; without any, the system returns at once.
- A side is out when its last building (walls do not count) is gone, or when it gives up. Armies without a base
  fight to the last unit. The original has no rule for this apart from giving up.
- Weaker opponents think less often, and an Easy one begins with half the warships; only on the level Brutal they get
  half as much money and people again.

Not ported: named operations with several groups and a common start, border patrols, automatic replacement of
losses in a patrol, saving the settings.

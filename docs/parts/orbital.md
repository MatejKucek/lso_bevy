# Launch pads and satellites

`lso_bevy shot space <file>` shows the sheet and the signs from above, `shot laser <file>` a laser from orbit. Of a rocket
`shot pad`, `liftoff` and `release` show the pad, the start and the end of its way, `shot foe` that of an enemy in the fog;
`shot liftoff <file> 4.5` is the picture 4.5 s after the start, and from 14.4 s on the satellite is let go. `lso_bevy controls` tries the sheet, a line by drag and by two clicks, and a launch.

## Controls

K (or the button "Orbit" at the top) opens the sheet. In the C# version it is H, which means "fly home" here.

- The buttons at the top build something on the pad that is selected, or else on the first free one.
- Launch a satellite: draw its line across the land, by drag or two clicks. It comes from where the line begins.
- Launch ammunition or an interceptor: click a satellite, on the sheet or on the land below it. If there is only one it can be
  for, it starts at once.
- Burn (laser): click the target; a drag also says in which direction the laser is to come. The line at the bottom says in
  how many seconds it burns.
- Strike (platform): click the target. Attack (hunter): click an enemy satellite. Pressed again, the button takes the order back.
- Line: another line for a satellite, from its next pass on. Auto: the hunter chooses its targets itself.
- A click on an own satellite shows its line, a right click looks there. A right click or Escape stops aiming.
- Everything that is aimed at the land can be aimed on the map in the corner.

## What works

- A pad builds one thing at a time from steel, oil and chips that trucks and workers bring; money is paid at once. It stops when a
  good is missing and goes on when it arrives. Cancel gives the money back and leaves what has not been used.
- The satellite goes exactly along the line that was drawn: 60 s over the map, 120 s on the other side. If a line is
  too short or beside the map, the order is refused and the reason is told; nothing is moved.
- Recon sees 2.5 km around it, the others 1 km, past hills, houses and smoke.
- Laser: burns a circle of 40 m for 1.5 s, once in each pass, as soon as it is within 1 km. It also burns houses and mines.
- Platform: 8 warheads, one every 10 s while it is over the map. They are the same as those of an ICBM: the warning, the
  crater and the defence against them are the same, too.
- Hunter: 4 missiles, 20 s each. Without missiles it rams its target, and both are gone. On Auto it takes the most dangerous one:
  platform, laser, hunter, recon.
- Interceptors, new warheads and new missiles go up with a rocket of their own.
- Everybody sees a rocket, also through the fog of war: the rocket itself, its fire and smoke, a sign in the colour of its
  owner, rings on the map in the corner and a message that leads there. The pad stays hidden, and what the rocket carries is
  only shown to friends and to those with an uplink; the others see a point of light.
- A rocket leaves its pad slowly and is in orbit after 14.4 s (`climbed`).
- Rockets can be shot down while they climb, by whatever shoots at an ICBM; the satellite is then lost.
- Without a finished pad nobody sees or commands his satellites. They fly on, and what they have been told waits.
- Satellites of those with whom there is peace or an alliance cannot be a target, and the laser spares their units.
- Research: `Nations::may_launch`, asked when a pad is placed and when something is ordered on it. Its bonus makes pads faster
  (`Stat::Orbital`).
- As long as there is no pad with something on it and no satellite, the whole part costs one comparison per tick (`Orbit::is_idle`).

## How it looks

`src/render/launch.rs` follows each rocket by the number of its round. The boosters fall off 620 m above the pad, the first stage
at 2200 m; both burn up in the air and harm nobody. Orbit is 6 km up, above most cameras. So the end of the flight (nose
opens, satellite comes out, wings unfold, it flies off along its line; 9 s) and satellites that pass are shown between camera
and land, as large in pixels from everywhere. They throw no shadow.

`tools/space_models.py` makes the rocket, its parts and the satellites in Blender, `tools/space_trim.py` the texture they share
(`SpaceTrim`). Part 8 of a model is a wing that folds like a fan (`Copy::folded`, `mass.wesl`).

## Different from the C# version, or left out

- The machine uses it as `machine.md` says.
- In the C# version a laser spares only its owner.
- The missile of a hunter cannot be seen, only the explosion.
- The sheet has a page button where the C# version scrolls.

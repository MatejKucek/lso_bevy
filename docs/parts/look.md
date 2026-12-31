# Look: sky, weather, water, overlays, signs, ruins, statistics

**Sky and weather** (Menu, Settings, Weather; only for the picture, the battle does not change)
- Clear, overcast, rain, snow, fog. Light, haze, colour of the sky, wet or white ground and waves go with it.
- Haze takes the colour of the sky behind it. Shadows of clouds move over land and water.
- Beyond the edge of the map land and sea go on.
- On clear days haze glows towards the sun, and shadows of clouds fall through it (`air.wesl`, `sunbeams`).

**Film** (`src/render/film.rs`, `assets/shaders/film.wesl`; Menu, Settings, Picture)
- The picture is measured on the graphics card. Its exposure is corrected within narrow limits, hardly upwards, so that
  land under the veil stays dark. Then it gets contrast about middle grey, a soft tone curve, a little more colour
  and slightly darker corners. Signs and panels are drawn later and do not change.
- Four looks: plain (nothing of this, as it was before), soft, film (at the start) and dark.

**Light of fires** (`src/render/fires.rs`)
- Everything that burns in a frame is gathered into up to 32 lamps, fires close together into one. They light land, water
  and units as lights of Bevy without shadows, and smoke and dust in `puff.wesl`.
- With the film they cost about 0.5 ms of the graphics card in a battle of 20 000 units, 0.2 ms at a quiet base.

**Ray tracing** (`src/render/rays`, `assets/shaders/rays.wesl`, `rays_place.wesl`, `lit.wesl`; Menu, Settings; off at the
start)
- Three steps: shadows of the sun; also shade from the sky, which darkens corners and the ground under things; also
  reflections in water. What rays find out takes the place of the shadow maps, which then stay empty.
- The graphics card writes the list of everything rays can hit from the same copies that are drawn, and builds the search
  structure from it in every frame. Four rays go to the sun and four to the sky for each pixel, and the result is
  softened over 4 × 4 pixels. Nothing is carried over from earlier frames, so nothing drags behind.
- It needs Vulkan and a graphics card with ray queries; without them the setting reads "not here".
- RTX 5070 Ti, 2560 × 1440, everything on: 1.2 to 1.6 ms of the graphics card, 4.1 ms in woods; shadows alone 0.7 to 1.0 and
  2.2 ms. 250 MB of its memory. The first time it is switched on the picture stops for 0.2 to 0.5 s.
- Missing: reflections in anything but water; shadows of trees further than 900 m; what stands well outside the picture;
  shadows and haze on what is seen in a reflection. Radars and wheels throw the shadow of their resting pose.

**DLSS** (`src/render/dlss.rs`; Menu, Settings; off at the start; only in builds with the feature `dlss`)
- NVIDIA's library makes one large and smooth picture of a smaller one and of those before. DLAA paints as large as the
  screen, quality 67 % of its width, balanced 58 %, performance 50 %. It takes the place of the smooth edges.
- To build it on Windows: read NVIDIA's license, `python tools/get_dlss.py --accept-nvidia-license`, then
  `cargo run --release --features dlss`. The files go into `sdk`, which git ignores. `nvngx_dlss.dll` has to lie beside
  the program; the build puts it there. Whoever gives the game away with it owes NVIDIA the notices of its guide.
- When the game starts, the library looks for a newer version of itself, which may go to NVIDIA over the internet.
- It has to know how far everything has moved since the last picture. Units, rounds, rockets, satellites, wrecks and
  trees say so (`Lists::moving`). Legs, wheels, smoke, fire, tracers and rain do not. Whatever is new and moves needs it.
- It costs 0.8 to 1.0 ms at 2560 × 1440 (RTX 5070 Ti) and pays off where painting is dear: woods 3.5 to 2.5 ms, a battle
  3.9 to 2.8 ms; in a plain base it costs as much as it saves. With ray tracing it saves about half.

**Water**: waves in four sizes, rough and smooth patches of wind, colour by depth with bright sand and threads of
sunlight in the shallows, foam as a net of threads at the shore, in breakers and on white caps, the sky in it. Ships leave
wakes with light green water in them, vehicles tracks that fade after 40 s.

**Fire and smoke** (`src/render/effects.rs`, `puffs.rs`, `assets/shaders/puff.wesl`)
- One list of soft pictures. Each can be worn (rags and holes grow with its age), burn (white hot, orange, dark red, then
  soot) or be stretched into a streak: tracers, sparks, clods of earth and the fire of barrels and rockets are streaks.
- The ball of an atomic explosion is a ring that rolls, hottest inside and below. Its puffs boil: fire is seen through
  cracks in the soot, white at first, then orange and dark red, and out after 15 s.
- A rocket's start (`launch.rs`): fire in three layers with knots of light, its glow on the ground, clouds out of the trench
  of the pad, dust, ice from the tanks, and a column of smoke that the wind bends for 24 s.
- Curls of smoke throw shadows on each other. Sparks, earth and water fall in bows.
- An explosion in the sea throws up a column that falls back and leaves foam for 9 s; so does a ship that is lost.

**Roads and airfields** (`src/render/paving.rs`, `grain.rs`, `assets/shaders/paving.wesl`)
- Everything paved is a list of shapes on the graphics card, with a grid that tells which are near. The shader of the
  land finds for each pixel how far it is to their edges, so nothing is laid over the ground, edges stay sharp however
  close one is, and weather and veil cover them like the land. The top of a bridge uses the same shader.
- Roads: round corners, lines that stop at crossings, a line to wait at on the right side, tracks of wheels, patches,
  seams, cracks, dust at the edges, and ends that crumble into the land.
- Airfields: asphalt runways with threshold, number after the compass (north is up on the map), aiming points and
  rubber; concrete slabs for taxiways and stands, bows in the yellow lines, lines to wait at in front of the runway,
  numbers and oil on the stands. Paving is laid a little wider than aircraft use it, only in the picture.
- Snow: wheels keep two tracks clear in each lane, crossings are driven bare, runways and aprons are swept with a bank
  of snow along their edges. Hardly any stays on units, so that one can tell them from the ground.
- Asphalt, concrete, cracks and digits are worked out when the first match begins; there are no files for them.

**Over the picture** (row of buttons at the lower right, on top of the orders)

| Key | Button | Shows |
|---|---|---|
| F4 | Ranges | weapons (orange), against aircraft (light blue), radar (green), sonar (blue) of the selection; on at the start |
| F9 | Sight | what the own side sees now (grey), reach of its radar and sonar |
| F10 | Danger | reach of all enemy weapons one knows of, pink against aircraft |
| F11 | Supply | which goods are carried where; dashes run along, longer ones for more carriers |
| ` | Front | the line halfway between own and known enemy land and troops |
| [ | Oil | where a refinery or a rig brings how much, over land, sea and the small map: violet is little, yellow the most, grey nothing |
| ] | Ore | the same for steel from a pit |

Many circles are drawn as one outline.

**Statistics** (button at the top, menu, and at the end of a match): a table, and curves of army, economy and losses of
every side. The simulation notes them every 5 s.

**Signs over own units** (when the unit is large enough in the picture): one to three chevrons for the rank, no
ammunition, holds its fire, hidden (ambush, or a submarine under water), in repair, and how many are aboard.

**What is left of a battle**
- Buildings shake, lean and go down in dust; heaps of rubble stay for 100 s, smoke at first, and make room for a new
  building at once. Wrecks and the fallen stay for 25 s and then sink.
- Rotors turn as long as a helicopter or drone is in the air. The doors of an aerial factory open for aircraft on
  their way in and out.

**Models**
- Colour, slopes, roughness and metal come from textures; the owner's colour is a part of them.
- Wheels roll and tracks run as far as the vehicle drives, barrels jump back with each shot, rotary guns, propellers and
  radars turn, flags wave.
- Houses are models stretched to the size of the house. Trees are models up to 230 m from the camera, and crossed
  pictures behind that.

**Pictures**: `shot sky|harbour|ranges|supply|danger|stats|signs|ruins|hangar|crossing|stands <file>`, any view with `+overcast`, `+rain`,
`+snow` or `+fog` behind it. `yaw:220` and `pitch:15` turn the camera, `look:plain` takes another look.
`rays:shadows|sky|all` follows rays, and `compare:3` stops the match and measures without and with them in turns: a picture
of each beside `<file>`, and all times in a `.tsv`. `compare:3:live` lets the match go on. `dlss:dlaa|quality|balanced|performance`
switches DLSS on, `compare:3:dlss` compares its steps, and `pan:0.5` swings the camera meanwhile, metres per frame.

## Frame time

The processor is the limit, not the graphics card. Three things made the difference (`src/render/pace.rs`,
`weather.rs::keep_light`, `game/minimap.rs`):
- The systems of the engine run one after the other instead of being handed to 16 threads. Nearly all of the few
  hundred only look whether something changed. The game and the drawing remain on two threads, and lists of units are
  still made by all.
- The light of the sky on everything is worked out for half a second every 10 s and when the weather changes, not in
  every frame.
- The minimap is drawn over four frames; drawing its land anew every 3 s cost one frame 20 ms.

| ms per frame, 1920×1080, median of 4 alternating runs | p50 before | after | p99 before | after |
|---|---|---|---|---|
| base | 9.1 | 6.0 | 20.2 | 8.5 |
| works | 9.4 | 7.4 | 18.3 | 10.2 |
| clash, 20 000 units | 10.4 | 7.4 | 19.6 | 10.8 |
| front, 20 000 units in view | 11.4 | 8.8 | 66 | 18.0 |
| map, 100 000 units fighting | 13.9 | 10.4 | 31.7 | 18.5 |

Other programs were running; the best runs of `front` and `map` had a p99 of 16.6 and 16.4 ms. In `front` the graphics
card needs 9 ms, half of it for the land and the models of the units.

To find such things: build with `--features bevy/trace_chrome` into a target folder of its own, and set `TRACE_CHROME`.

## Left out, or simpler than in the original

- Clouds are a layer of the sky and shadows on the ground; one does not fly through single clouds. No time of day.
- Water does not mirror things that stand at it, only the sky. Waves do not lift ships.
- Rain and snow fall straight through roofs; no lightning, no puddles.
- No sheets of what a unit under the mouse can reach, no heat map of losses, no reach of planned buildings beyond
  what the placing of a building shows anyway.
- Signs for "stunned" and "no fuel": the first is shown by sparks, fuel does not exist here.
- Lamps of the models do not glow, buildings do not show damage before they fall, and soldiers carry no weapons in
  their hands.
- Buildings do not break into pieces of their own model; the heap is one model for all, only stretched.
- Hangar doors only at the aerial factory; the gates of roads and walls belong to the part "works".

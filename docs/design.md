# Design: Nodewright

> *Nodewright* is the working name the owner chose.
> Every name below (units, resources, structures) is ours and is also open to
> change. All numbers are starting values in the data-driven ruleset (§9),
> picked for our own balance, not copied from measurements of the original.

## 1. Pitch

A real-time territory game on an abstract lattice. Players grow a network of
**nodes** from their **core**, close loops of powered nodes to **claim** the
cells inside, and convert territory into **energy** to field three kinds of
**drones**: **riggers** power and mend nodes, **lancers** fight drones, and
**sappers** knock out rival nodes to unravel their claims. The last core
standing (or the first team past the territory goal) wins. It's built for 2 to
16+ players on LAN, with online play later, and AI opponents for solo play.

## 2. What carries over, what changes

### Kept from the original

| Mechanic | Why we keep it |
|---|---|
| Lattice board; cells are the unit of ownership | Clean and readable; the heart of the genre |
| Nodes on lattice points, placed only orthogonally next to your own node | Territory grows as a connected network, giving natural frontlines |
| New nodes start unpowered; a rigger must power them | Splits "plan" from "execute" and makes riggers valuable targets |
| A region is claimed when **every boundary point** holds a powered node of yours (any closed loop, not just rectangles) | The confirmed rule; elegant and easy to preview |
| Income grows with the share of the board owned | Territory is the economy, so every claim matters |
| Three roles: build/repair, fight, break | Rock-paper-scissors pressure with simple controls |
| Units act on standing orders, with optional direct steering | Low APM, fits touch screens |
| Pickups that fund upgrades | A reason to venture out early |

### Changed

| Original behaviour | Problem | Our change |
|---|---|---|
| One broken node on the 1×1 home ends the game | Sudden, swingy losses; punishes looking away | The **core** is a 2×2 claim with a **core integrity** pool. While any of its 8 boundary nodes is down, the core loses integrity over time; it falls at zero. Riggers can restore nodes to stop the drain. (Values in the ruleset.) |
| Income stepped by share, which snowballs | Runaway leaders; repetitive late game | Income = base + a **concave** function of territory share (diminishing returns), plus a per-drone **upkeep**. Both are curves in the ruleset |
| Pickups only spent between campaign levels | Skirmish and multiplayer have no in-match progression | **Shards** are collected in a match and spent **in match** at the core to unlock drone tiers. The campaign also carries persistent unlocks |
| One AI style that's either passive or rushes, depending on map | Reviewers found the game repetitive | Several AI personalities and difficulty levels (§8), plus varied maps and objectives (§4) |
| Fixed close-up camera, only about 7 columns visible | Poor overview; occlusion | Free camera with zoom out to the whole map (§6) |
| Square boards up to 32×32, ≤10 players | Too small for 16 | Board sizes and shapes come from map data; target up to 256×256 cells and 16+ players |
| Enemy enclosures can't be contested except by breaking their nodes | No push-and-pull | Same rule (it works), but sapped nodes can be **captured**: a rival's node that stays dark long enough becomes neutral, and you can node that point yourself |

## 3. Roster (our names, data-driven)

Three roles with tiers, all defined in the ruleset so mods can add or replace
them. The starting set has **three tiers per role** (nine drones) rather than
five. Fewer, more distinct units are easier to balance and read on small
screens; data can add more.

| Role | Tier 1 | Tier 2 | Tier 3 |
|---|---|---|---|
| Rigger (power and mend nodes) | **Wisp**: cheap, slow | **Spanner**: faster, mends while moving | **Kite**: flying; ignores ground blocking |
| Lancer (fight drones) | **Pike**: melee | **Volley**: short ranged, splash | **Bulwark**: tough; slows nearby rival drones |
| Sapper (knock out nodes) | **Gnaw**: slow drain on one node | **Fuse**: area drain on several nodes | **Wraith**: flying; can cross claims |

**Territory is a wall** (the owner's memory of the original, now our rule):
rival ground drones can't enter claimed cells, and closing a loop destroys any
rival ground drone inside it. Sappers therefore work rival nodes from outside
the claim, and a drone at home is safe from ground lancers. Flyers ignore both
rules. This makes territory a defensive shape too. (The prototype paths drones
around claims cell by cell.)

## 4. Board, maps and modes

- **Maps** are data: size (any width and height), blocked cells or points (new;
  holes and walls give shapes and chokepoints), start positions with symmetry
  metadata, shard spawn points, and optional **relays**: points that boost the
  income of whoever's claim contains them, giving fights a focus.
- **Generator:** symmetric procedural maps for N players (rotational or
  mirror symmetry for 2, 3, 4, 6, 8 or 16 players), so any player count gets a
  fair layout.
- **Modes** (chosen when setting up a match):
  - *Last core standing* (free-for-all or teams), with a **stalemate
    breaker**: if nobody is knocked out or gains ground for a while, a
    sudden-death countdown starts and the largest territory wins when it
    runs out. This is the default (owner's call, 2026-12-13).
  - *Dominion*: first to hold X% of the board for T seconds, or last core
    standing, with the same stalemate breaker.
  - *Timed*: highest share when the clock runs out.
  - *No time limit*: last core standing only, for players who want a
    fight to the finish.
  - Teams can share vision and may share territory (team claims merge, so
    loops can use allies' nodes; a ruleset flag).

## 5. Rules sketch (initial ruleset)

- Tick 60 Hz, with the ruleset in real units (per second, ms). Energy is an
  integer in milli-units.
- **Simultaneous actions are fair.** Players act in a turn order that rotates
  every tick, so no player id wins every same-tick conflict (two nodes on
  one point, two loops closing at once). Drone tie-breaks have no preferred
  direction. See [balance.md](balance.md).
- **Win conditions** are ruleset settings (`WinRules`), sent to clients at
  join. Last core standing is always on. The others are optional:
  - dominion: hold X‰ of the board for T ms;
  - time limit: the largest share wins;
  - stalemate: when nobody has been eliminated, and no player has beaten
    their own best share by a step (1% of the board), for `stall_ms`, sudden
    death starts. It runs `sudden_death_ms` and can't be called off; then the
    largest share wins. Only the last core standing ends it sooner.

  Every share comparison is strict: a tie for the lead plays on until it
  breaks. Defaults: stall 3 min, sudden death 3 min, from the balance runs
  in [balance.md](balance.md).
- Placing a node costs energy, with a small surcharge per step of graph
  distance from your core, so tentacles are a choice.
- Claim test: when a node's state changes, re-run the enclosure flood fill
  locally (the bounding box of the affected loop, growing as needed). Cells
  cut off from the board edge by walls of powered nodes, where a wall is an
  edge with both endpoints holding the same player's (or team's) powered
  nodes, become claimed. Rival-owned cells inside keep their owner (open
  question 6 in the original).
- **Standing orders** (built 2026-12-14): each drone kind can have a focus
  point, set for all drones of that kind at once and kept for new ones.
  Sappers drain the reachable rival nodes nearest it, riggers mend the
  nodes nearest it first, and lancers guard it: they fight rival drones
  within `guard_cells` (4) of it and otherwise wait there. Without an order,
  drones pick the nearest work themselves. Orders are free. In the client,
  with a drone tool held, clicking outside your territory (or Shift-clicking
  anywhere) gives the order, and X or clicking it again takes it back. Direct
  steering of single drones isn't built.
- A sapped node goes **dark** (inactive, but still owned). After a
  ruleset-defined timeout it becomes neutral.
- Shards spawn on a timer on neutral cells (later, map-defined points) and are
  **collected by claiming their cell**, as in the original by the owner's
  memory. That ties pickups to the core loop.

## 6. Camera, visibility and presentation

Goal: always know who owns what and what will happen if you click.

- **Camera:** an orbit camera around a focus point on the board. See
  *Camera controls* below.
- **Ownership readability:**
  - claims use colour **and** a pattern per player, with palettes tested for
    the common colour-vision deficiencies;
  - node state is shown by shape, not just colour: hollow (unpowered),
    solid (powered), cracked (dark);
  - the player can choose their own colour for "me", allies and rivals.
- **Hover previews:** in node mode, hovering a point shows legality, cost,
  and the cells that would be claimed if the hovered node (plus any
  queued ones) were powered. Dragging lays a node path along the lattice,
  with a running cost.
- **Rings and lines:** selected drones show their range ring and a line to
  their current target. Sapper targets on your nodes are shown as warnings.
- **Minimap:** territory, drones as dots, shards and pings. Click or tap to
  move.
- **Occlusion:** tall models (core, drones) fade where they cover the cursor
  or a selected object. Models can be scaled down at high zoom.
- **Alerts:** an edge-of-screen indicator and a sound for "node under
  attack" and "core integrity draining".

  Built so far (2026-12-16, `client/src/minimap.rs` and `alerts.rs`): the
  minimap sits at the top left, under the resource strip. It shows the
  whole board north up: territory (yours a little brighter), cores as
  framed badges, shards, drones as dots, alert pings, and the outline of
  what the camera sees, which turns with the view. Pressing it moves the
  view there; dragging keeps moving it. It's painted on the CPU, about 320
  pixels across, 20 times a second. An alert is raised when one of your
  nodes is being sapped (its sap progress grows) or your core loses
  integrity; nearby trouble of the same kind is one alert, and it fades
  4 s after the last sign. While it's off screen, a round badge ("Node" or
  "Core", amber or red) sits at the screen's edge with an arrow towards
  it, and pressing the badge takes the view there. Not built: pings from
  other players, the compass for a rotating minimap (the "N" mark is
  fixed, as the minimap doesn't rotate yet), and alerts for allies.
- **Touch:**
  - one-finger pan; pinch to zoom; two-finger twist to rotate;
  - tap selects; long-press opens orders;
  - drag from a drone to steer it;
  - node paths: tap then drag, with a confirm button (no accidental
    spending);
  - all hit targets at least about 9 mm.

  Built so far (2026-12-14, `client/src/touch.rs`): a tap does what a click
  does (place a node, launch a drone, give an order, press a button); a
  long press gives a drone order anywhere, as Shift-click does; one finger
  drags a node chain with the node tool and pans with any other; two
  fingers pan, pinch and twist. Gestures that start on the HUD stay with the
  HUD. Touch screens get their own layout (2026-12-16), made for a
  landscape phone of about 760×360 dp: every hit target is at least 48 dp,
  a sub-page's Back sits beside its heading, and the help goes in a column
  at the right. Not built: steering single drones, the confirm button for
  node paths (a chain is placed as you drag, as with the mouse), and
  checking the layout on a real phone. The interface shrinks to fit
  screens smaller than 1280×720 logical pixels (760×360 for the touch
  layout) and keeps clear of the system bars.

### Camera controls (owner requirement)

**Zoom sets the angle.** One zoom axis drives both distance and pitch along a
tunable curve:
- **Close** (about 6 cells across): about 35° pitch, a low cinematic view
  where drone silhouettes read well.
- **Middle** (about 15–25 cells across): about 55°, the classic RTS angle,
  comparable to the default views of Warcraft III and StarCraft II.
- **Far:** the pitch eases to 90° and the projection blends into
  orthographic. At the last zoom step, the whole map is visible straight down
  (a strategic view in the spirit of Supreme Commander).
  - The lattice fades into a territory map.
  - Drones become role icons and cores become badges.
  - Effects scale down, so 16 players on 256×256 still reads cleanly.

**Behaviour:**
- Zoom goes towards the cursor: the board point under the pointer stays put.
- Zoom and rotation glide with frame-rate-independent smoothing, so they're
  smooth at any refresh rate.
- A notched wheel steps about 15% per notch; trackpads and analog sticks are
  continuous.
- An optional tilt override shifts the pitch away from the curve. It resets
  when you double-tap the reset key.

**Rotation:** free yaw around the focus point. An option snaps to 45° steps.
A compass on the minimap shows north. The minimap stays north-up, with the
view cone turning; an option rotates the minimap instead.

**Default bindings** (all rebindable; each axis can be inverted and has a
sensitivity setting):

| Input | Zoom | Rotate | Pan | Other |
|---|---|---|---|---|
| Mouse wheel (notched) | vertical wheel | horizontal wheel (tilt-wheel or thumb wheel) | (none) | (none) |
| Mouse buttons | (none) | Shift + middle-drag (horizontal) | middle-drag grabs the board | Shift + middle-drag vertical: tilt override |
| Keyboard | `+` / `-` | Q / E (45° steps; hold for continuous) | WASD / arrows; edge scrolling (toggle) | Home: reset to north-up, default zoom; Tab: jump to strategic view and back |
| Trackpad | pinch | two-finger twist (where the OS reports it) | two-finger swipe | Setting: swipe zooms/rotates like a wheel instead |
| Gamepad | right stick vertical | right stick horizontal | left stick moves the focus (camera follows a centred cursor) | right stick click: reset; the rest goes in the action map |
| Touch | pinch | two-finger twist | one-finger drag | two-finger vertical drag: tilt override |

Wheels and trackpads are told apart by the units the OS reports. Bevy's
mouse-wheel events say whether a delta is in lines (a notched wheel) or pixels
(a trackpad or smooth wheel). Each kind gets its own default mapping, so a
trackpad swipe pans rather than spinning the camera.

Moving rotation to Q/E frees Q from the select tool. Select is Esc or a right
click (cancel back to select), as in most RTS games.

**Limits:** the focus stays on the map; pitch never goes below about 30°; the
zoom range adapts to map size, so full zoom-out always fits the whole board.

### Smooth at any refresh rate (owner requirement)

- Rendering is fully decoupled from the 60 Hz simulation (ADR 0011). The
  client draws at the display's rate (60, 120, 144, 240 Hz and up), supports
  variable refresh (G-Sync, FreeSync, ProMotion), and offers an optional frame
  cap to save battery.
- Everything that moves is **interpolated** between simulation snapshots,
  on a steady playback clock, so motion is smooth at any refresh rate. This
  costs about 60 ms of display delay for drones at the default snapshot
  rate: one snapshot interval plus an adaptive jitter buffer.
- The camera, UI, hover previews, selection and effects run purely on the
  client at frame rate. Commands get **instant local feedback**: a ghost node
  appears on click, a spawn flash shows, an order line draws immediately. The
  authoritative result follows within about 30–60 ms on LAN.
- Animations and effects use real frame time, never ticks.

### Visually rich (owner requirement)

Our own art direction, deliberately unlike the original's look.

**Current direction (owner, 2026-12-13): "luminous tabletop, 3D units" (board D).**
Everything below about models and theme applies to D, which reuses C's
models in A's world. C was first picked tentatively, then superseded by D.

**Board C, "sci-fi frontier", which D builds on:**
- **Theme:** a military sci-fi theme in the spirit of StarCraft II.
- **Rendering:** stylised but detailed, like Warcraft III and Age of Empires
  III:
  - chunky, readable models with team-colour trims;
  - painted-looking metal and terrain;
  - a low key light with cast shadows;
  - bloom on energy.
- **The board:** a plated platform on rocky alien ground.
- **Nodes:** emitter masts that glow when powered, joined by energy fences
  along claim borders.
- **Cores:** tiered command hubs with a reactor ring.
- **Drones:** small vehicles: a hover rigger with arms, a tracked twin-gun
  lancer, a legged sapper with a drill.
- **Inspiration only:** no StarCraft II designs, silhouettes or signature
  shapes.

**Board D, "luminous tabletop, 3D units" (the pick for now):**
D keeps the same 3D cores, nodes and drones and the same camera as C, but
sets them in the luminous tabletop's world. Roughly:
- **The world:** a dark void around a flat board with a thin lattice.
- **Claims:** translucent fills with per-player patterns.
- **Walls:** glowing lines on the ground with flowing light.
- **Cores:** the hub, plus a light column with rings rising from the reactor.
- **Models:** dark gunmetal with emissive team trims, lit by a cool rim light.
  The light pools they cast on the board replace C's terrain.

C sits on the earlier "living miniature" end of the range, and D on the
"luminous tabletop" end.

C mixes two earlier candidates. The owner found the first the most node-like
and closest to the original, but wanted less flat units and more fidelity:
- **Luminous tabletop:** a dark, glossy board with light carried in the
  lattice. Powered nodes glow, walls show energy flowing between powered
  nodes, and claims fill with animated, emissive per-player patterns.
- **Living miniature:** a stylised diorama with soft daylight and shadows.
  Claims grow textured "terrain" in the owner's style, and drones read as
  small machines.

Either way:
- **Rendering:**
  - physically based materials with HDR, bloom and tone mapping;
  - soft shadows, ambient occlusion and anti-aliasing;
  - GPU particles.
- **Events that read well:**
  - a capture ripples out from the node that closed the loop;
  - a sapped node flickers, cracks and dims, with a visible drain tether
    from the sapper;
  - shards are bright pickups that burst into the claimer's colour.
- **Drones:** animated, with readable silhouettes per role.
- **Readability first:** effects never hide ownership. Patterns and node-state
  shapes stay legible under every effect, and the tactical view tones effects
  down.
- **Scalable quality:**
  - presets from Low (phones, integrated GPUs) to Ultra;
  - dynamic resolution;
  - instanced rendering for the lattice, nodes and drones;
  - territory as a tiny ownership texture (one texel per cell, updated as
    cells change), with each player's pattern drawn per pixel by a shader
    (`client/src/claims.wesl`).
- **Sharp at any size (owner requirement, 2026-12-14):** anything that can
  be resolution-independent is: shader-drawn patterns from distance
  functions (smoothed over exactly one pixel, fading to an even tint when
  too small to draw), meshes, vector fonts, SVG icons. Bitmaps that can't be
  avoided are at least 4K: shadow maps are 4096 on desktop (2048 on phones),
  and screenshots for docs are rendered at 3840×2160. Only formats with a
  fixed maximum are exempt (Windows .ico 256 px, Android launcher sizes).

Budgets to validate with prototypes:
- 144 fps at 1440p on a mid-range desktop GPU, with 16 players on 128×128;
- 60 fps on recent phones at Low or Medium.

### Sound

Built 2026-12-14 (`client/src/sound.rs`). Every sound is synthesised when the
game starts, from recipes in the code: FM bells, tones with pitch glides, and
filtered noise. No recorded or third-party samples are used, so there's
nothing to license and no sound files to ship. The palette matches the look:
glassy and soft rather than retro. `nodewright --write-sounds DIR` saves them
as WAV files to listen to.

- **Your actions**, at once: placing a node (a glass tick, varied slightly in
  pitch so chains don't drone), launching a drone, giving an order, a refusal.
- **What happens to you** (from the server's events): cells claimed (a rising
  arpeggio) or lost, a node starting to be drained (a two-tone alert), a node
  going dark, your core losing integrity (a low pulse), a drone of yours
  destroyed, a rival drone destroyed near yours, a shard collected.
- **The match:** its start, sudden death, a player knocked out, winning and
  losing.
- **The menu:** moving and opening pages, changing tools.

Each sound has a minimum gap between plays (alarms several seconds), so busy
moments don't turn to noise. Events elsewhere on the board are silent; the
menu's backdrop match is silent. A Sound setting (0–10) sets the volume.
The edge-of-screen alert badges are built (see *Alerts* above). Not built:
positional sound and music.

## 7. Scale (16+ players)

- No fixed player limit in the sim or protocol. Player ids are `u16`.
  Colours come from a generated palette plus patterns, so 16 players stay
  distinguishable.
- **Interest management:** clients receive full territory (cheap, run-length
  encoded per row) but drone details only within their vision when fog is on.
- Target performance: 16 players, 256×256 board, 1,500 drones at 60 Hz on a
  mid-range laptop host. A phone host is capped lower (§ADR 0007).

## 8. Single-player AI

- **Built on the same command interface as players.** The AI issues commands
  through the protocol, so it can't cheat on information or speed and can run
  inside the host or as a separate process.
- **Structure:** a utility-based planner over a few goals:
  - expand: pick loops that give the best claimed area per node, using
    the same preview the UI uses;
  - defend: lancers near threatened nodes;
  - raid: sappers at the weakest rival loop or core;
  - collect shards.
- **Personalities:** weight presets (built: balanced, builder, raider,
  turtle), so matches feel different. A table of AIs gets a mix.
- **Difficulty:** reaction delay, commands per minute and how well it
  decides, never economic bonuses, except an optional "handicap" slider that
  is shown in the lobby (not built). Built: Easy, Normal and Hard; what each
  does and how they measure against each other is in
  [balance.md](balance.md).
- **Scripted AI for tests:** deterministic, seed-driven bots used in
  rules tests and the determinism check.

## 9. Data-driven ruleset

All numbers live in a versioned ruleset file (RON or TOML). The host sends it
to every client at join (see ADRs). It covers:
- costs, speeds, hit points, damage and ranges;
- income and upkeep curves;
- core integrity and drain;
- the dark-node timeout;
- shard spawning;
- map and mode parameters.

Rulesets carry an id and a hash; replays record both.

## 10. Open design questions for the owner

- Whether to keep the working names above (core, riggers, lancers, sappers, shards).
- Is the sapped-node capture (changed table) a welcome twist or too far from
  the original's feel?
- Fog of war on by default, or off as in the original?
- Should team claims merge (shared loops)?
- Art direction: the luminous tabletop, the living miniature, or something else (§6)?

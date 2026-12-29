# Nodewright

An open-source real-time territory game on a lattice: grow a network of
nodes, close loops to claim cells, and field drones to power, defend and
break territory. It's a spiritual successor to a 1997 Mac game, written
clean-room from observed play. See [docs/design.md](docs/design.md) for what
we're building.

<!-- Both are the same moment of one match, rendered with: nodewright
     --name Kestrel --ai 5 --size 20 --seed 11 --autoplay --after 300
     --res 3840x2160 --screenshot top.png --view 10,10,0.94,0
     --iso iso.png --iso-view 10.3,9.7,19
     then each: magick X.png -quality 92 -define webp:method=6 X.webp
     Runs differ slightly, so always replace the two together. -->
<p align="center">
  <img src="docs/images/six-player-match.webp" width="49%" alt="A six-player match on a 20×20 board, five minutes in, seen from above. Each player's territory has its own colour and pattern, ringed by glowing nodes on the lattice, with a core at its heart and drones working the borders between them.">
  <img src="docs/images/six-player-match-isometric.webp" width="49%" alt="The same moment in a closer isometric view: four cores with their glowing spires, rows of nodes standing on the lattice, and drones meeting where the territories touch.">
</p>

Status: early prototype. Working so far:
- `crates/sim`: the headless rules simulation.
- `crates/ai`: a scripted AI.
- `crates/tools`: a match runner with an ASCII view, and the balance runner.
- `crates/proto`: the wire protocol and the client's world mirror.
- `crates/net`: the authoritative server, QUIC links and LAN discovery.
- `crates/client`: the Bevy game client (art direction D in
  [docs/art](docs/art/README.md)): board, territory, units, the RTS camera,
  placement with local previews, HUD, minimap and alerts, lobby, and the
  main menu.

```sh
cargo run --release --bin nodewright                       # the main menu
cargo run --release --bin nodewright -- --ai 3 --size 32   # straight into a four-player free-for-all
cargo run --release --bin nodewright -- --ai 1 --level hard   # one Hard AI (easy, normal, hard)
cargo run --release --bin nodewright -- --host --humans 2 --ai 2   # host on the LAN
cargo run --release --bin nodewright -- --join 192.168.1.20 [--fp HEX]
cargo run --release --bin nodewright -- --find             # join the first open LAN game
```

The main menu sets up a skirmish against the AI, hosts or joins a LAN game,
and holds your name and graphics settings (saved in
`~/.config/nodewright/settings.txt`, or the platform's config folder). It
works with mouse, keyboard (arrows, Enter, Esc) or gamepad (D-pad, A, B).
Alt+Enter (Command+Enter on macOS) switches fullscreen on and off, in the menu
or a match, and Ctrl+V (Command+V on macOS) pastes into name and address fields.
In a match, Esc (with no tool held), Start or the Menu button opens the
match menu. If the connection to the host drops mid-match, the game
reconnects by itself and you keep your seat; an AI plays it for you after a
minute away.

Playing: 1 node, 2 rigger, 3 lancer, 4 sapper, Esc or right-click to cancel.
With a drone tool, click your territory to launch one, or click elsewhere
(Shift-click anywhere) to give all drones of that kind a standing order:
sappers drain rival nodes near there, lancers guard it, riggers mend near it
first. X (gamepad X) cancels the order. Click or drag on the minimap (top
left) to move the view; when one of your nodes or your core is under attack
off screen, a badge at the edge points to it, and clicking it goes there.
Hold the button with the node tool to lay a chain. Wheel zooms (the view tilts
down to a map as you pull out), Q/E or the horizontal wheel rotates, WASD or
middle-drag pans, Tab toggles the overview. A gamepad's right stick zooms and
rotates, the left stick moves, A acts, the triggers change tools.

On a touch screen: tap to act (as a click), long-press to give an order
anywhere, drag one finger to pan (or to lay a node chain with the node tool),
and use two fingers to pan, pinch-zoom and twist. Android's Back button works
as Esc.

For checking visuals without a display, the client renders one frame
offscreen and exits:

```sh
nodewright --ai 3 --screenshot shot.png --after 30 [--res 1920x1080] \
           [--view X,Y,ZOOM,YAW] [--cursor PX,PY --tool 1] \
           [--iso iso.png [--iso-view X,Y,CELLS]]
nodewright --menu --screenshot menu.png --after 5 [--page skirmish|host|join|settings]
nodewright --touch --menu --screenshot phone.png --after 5 --res 2400x1080 --density 2.625
```

`--iso` also saves the same moment in an isometric view without the
interface: the whole board, or CELLS cells across, centred on X,Y. Repeat it
for more views. `--touch` uses the touch-screen layout (as on Android), and
`--density` sizes the interface as a phone of that density would (2.625 is
a 420 dpi phone).

`NODEWRIGHT_CONFIG=DIR` keeps settings in another folder (tests, portable
installs). `nodewright --write-sounds DIR` saves the game's sounds (all
synthesised in code) as WAV files.

Other tools:

```sh
cargo test                       # rules, protocol, networking and client tests
cargo run --release --bin simrun -- --size 12 --players 2 --seed 3
cargo run --release --bin balance -- --seeds 256 --rotate all   # AI-vs-AI stats, see docs/balance.md
cargo run --release --bin balance -- --size 16 --rotate all --ai hard,normal   # AI levels head to head
cargo run --release --bin nodewright-server -- --humans 2 --ai 2 --level hard  # headless LAN host
cargo test -p net --test discovery -- --ignored                   # mDNS check (needs multicast)
```

Building needs a C compiler (for the networking's TLS library), and on
Linux the sound and gamepad headers. Platform notes, Windows builds, the
Android app and quick archives: [docs/building.md](docs/building.md).
Release packages and how to verify them: [docs/packaging.md](docs/packaging.md)
and [SECURITY.md](SECURITY.md), which also says how to report a security
problem.

- Design: [docs/design.md](docs/design.md)
- Decisions: [docs/decisions/](docs/decisions/README.md)

License: GPL-3.0-or-later (see [LICENSE](LICENSE) and ADR 0001).

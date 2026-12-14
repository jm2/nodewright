# Balance runs

`balance` plays many AI-vs-AI matches headlessly, in parallel:

```
cargo run --release --bin balance -- --seeds 1024 --rotate all
cargo run --release --bin balance -- --size 24 --players 4 --seeds 64 --rotate all --dominion 350:30 --limit 1200
cargo run --release --bin balance -- --mode endless          # no stalemate breaker
cargo run --release --bin balance -- --stall 120:180         # stall 2 min, sudden death 3 min
```

`--mode` picks a win preset (`last`, `dominion`, `timed`, `endless`); the
other win flags adjust it. `--ai hard,easy` gives the player ids AI
profiles in turn (levels `easy`, `normal`, `hard`; styles `balanced`,
`builder`, `raider`, `turtle`; for example `normal-raider`).

`--rotate all` plays every seed once per rotation of the start positions.
That separates an advantage tied to a player's id (processing order) from one
tied to where it starts.

The report gives:
- win rates by id and by start;
- match length and timeouts;
- how often the share leader at 30 s to 5 min goes on to win;
- comebacks: the winner was at least 5 points of share behind at half time.

The AI is the scripted `Expander`, so treat these numbers as statements about
the rules *as played by that AI*. They are not about the game's real balance.

## Fairness bugs found and fixed (2026-12-13)

The first 2-player runs (12×12, 2,048 matches) had one start winning **63.5%**
even though the two starts mirror each other. The causes:

1. **Drone target ties went to the lowest (x, y).** Riggers and sappers
   choosing between equally near nodes always took the top-left one. From
   one start that's the front line, from the other the back. Ties now break
   by a hash of drone id, point and a per-match salt. Without the salt, drone
   1 had the same tie-break luck in every match, which showed up as a 56%
   edge for player 1.
2. **The AI launched drones from its core's top-left cell.** That's the
   corner facing the middle from one start and facing away from the other.
   It now launches from the core cell nearest the board centre, and builds
   ring nodes nearest the centre first, with random ties.
3. **Simultaneous commands always favoured player 0.** For example, both
   players placing on the same point in one tick. Players now act in a
   **turn order that rotates every tick** (`World::turn_order`). Commands and
   claim updates both use it.
4. **Stale claims after a release.** When a player's region sat inside a
   rival's loop and was released, the rival only claimed it once its *own*
   walls next changed. A release now triggers a second claim pass for
   everyone in the same tick.

## Results after the fixes

**2 players, 12×12, 1,024 seeds × 2 rotations, last core standing, 20 min cap:**
- By id: 49.8% / 50.2%. By start: 50.6% / 49.4%.
- 93% of matches decided. Median length 6 min; 90% end within 10 min.
- Early leader goes on to win: 49% at 30 s, 47% at 60 s, 68% at 2 min,
  80% at 3 min, 90% at 5 min. The opening isn't decisive and the mid-game
  is.
- Comebacks: about 9%.

**4 players, 24×24, 64 seeds × 4 rotations:**
- Last core standing alone: **no match ended in 20 minutes** (0 of 1,024).
- With dominion at 35% held for 30 s plus a 20-minute limit, every match went
  to time. Nobody reached 35%. Starts were fair at 24–26.5% each.

## Stalemate breaker (2026-12-13)

The owner chose: last core standing stays the default, with stall detection
that starts a sudden death of a few minutes, after which the largest
territory wins. "Stalled" means nobody has been knocked out and no player
has beaten their best share by 1% of the board.

| Setup | Stall, sudden death | Decided | Sudden death reached | Length (median, max) |
|---|---|---|---|---|
| 2p 12×12, 1,024 | off | 92.6% | - | 6:03, 19:58 |
| 2p 12×12, 1,024 | 2 min, 3 min | 99.7% | 70% | 6:13, 9:55 |
| 2p 12×12, 1,024 | **3 min, 3 min** | **99.7%** | **44%** | **6:13, 10:55** |
| 4p 24×24, 128 | 2 min, 3 min | 100% | 100% (median 9:24) | 12:24, 15:17 |
| 4p 24×24, 128 | **3 min, 3 min** | **100%** | **100% (median 10:24)** | **13:24, 16:17** |
| 16p 64×64, 4 | **3 min, 3 min** | 100% | 100% (median 19:24) | 22:24, 24:55 |

With 3 + 3 minutes, 82% of decided 1v1 matches still end by a core falling,
and the median length barely moves (6:03 to 6:13); the breaker trims the
long tail. Four- and
sixteen-player AI matches always reach sudden death, because the AI can't
finish a core (below). The 0.3% left undecided in 1v1 were exact ties at the
end of sudden death, which play on.

## AI levels, styles and standing orders (2026-12-14)

Players (and the AI, through the same command) can now give each drone kind
a **standing order**: a focus point. Sappers drain the reachable rival nodes
nearest it, riggers mend the nodes nearest it first, and lancers guard it
(they fight rival drones within `guard_cells` = 4 of it and otherwise wait
there). See design.md §5.

The AI has three levels and four styles (`ai::Profile`). Levels change how
it decides, never its income. Measured with `balance --ai` (1v1: 16×16, 128
seeds × both starts; 4-player: 24×24, 32 seeds × 4 rotations, two seats per
level):

| Matchup | 1v1 | 4 players |
|---|---|---|
| Normal vs Easy | 83% | 72% |
| Hard vs Normal | 70% | 64% |
| Hard vs Easy | 77% | - |

| Style (all Normal) | 1v1 vs Balanced | 4-player share of wins |
|---|---|---|
| Balanced | - | 21% |
| Builder | 47% | 39% |
| Raider | 53% | 20% |
| Turtle | 59% | 21% |

Builders do best in big free-for-alls, which sudden death decides on
territory; that's left as their strength.

What the experiments showed (each change measured head to head):

- **Lancer numbers decide fights.** Whoever has more lancers wins the drone
  war, and then even a few sappers break the loser's rings. Buying "the
  first drone I'm short of that I can afford" fields lancers steadily and
  beat a version that saved for sappers 99.6% of the time. Normal now keeps
  one lancer more than its strongest rival (up to 12), buys sappers only
  once it has that edge, and saves for what it chose. Easy keeps the
  impulsive buying.
- **Focus fire loses.** Sending every sapper at one rival's core, or at the
  nearest edge of one rival, lost to letting sappers spread out (45% in
  1v1, 23% of 4-player wins): the defender's riggers mend one gap at a
  time, so several gaps at once are what break a ring. Posting lancers away
  from home as escorts or guards was worse still: unordered lancers hunt the
  nearest rival drone, which is already good defence, and without them the
  riggers were picked off (43 riggers lost to 3 in one traced match).
- **Where orders do help:** in sudden death (and for Raiders, all match in a
  free-for-all) sappers press the territory leader; riggers go to the core's
  ring first while the core is being drained; Hard adds two riggers while
  its nodes are being sapped.
- **Riggers drive territory.** Powering nodes is the expansion bottleneck,
  so styles with fewer riggers fell far behind (Raider won 0% of 4-player
  matches with three riggers). All styles now field about six.

With every seat on Normal: 1v1 on 12×12 ends with a core falling in 79% of
decided matches (82% with the previous AI), median 5:55. Four players on
24×24 still always reach sudden death (median start 9:26, length 12:26).

## Open

- **Four-player matches always go to sudden death.** This is the rules
  more than the AI: riggers inside their own territory can't be reached by
  ground lancers, and they re-power a node twice as fast as a sapper drains
  it (1.5 s against 3 s). Sappers that slip through a gap are destroyed when
  the ring closes again. Options for the owner, if knockouts should be
  likelier in free-for-alls: lancers that strike across a border at drones
  within reach (open question 7 in open-questions.md asks whether the
  original allowed it); a slower repair of dark nodes than of new ones; or
  the tier-2 and tier-3 drones in the roster (a ranged lancer, a flying
  sapper), which are designed to break this.
- Sudden death could change the rules as well as start a clock (for
  example, cores drain faster), to make knockouts likelier before it ends.
  Not done: the owner asked for territory to decide it.

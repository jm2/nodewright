# Balance runs

`balance` plays many AI-vs-AI matches headlessly, in parallel:

```
cargo run --release --bin balance -- --seeds 1024 --rotate all
cargo run --release --bin balance -- --size 24 --players 4 --seeds 64 --rotate all --dominion 350:30 --limit 1200
```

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

## Open

- **The 4-player stall is mostly the AI.** Its sappers spread over three
  rivals instead of focusing one core, and riggers repair faster than
  scattered damage lands. Next AI steps:
  - focus fire on the weakest neighbour;
  - escort sappers with lancers;
  - prefer cutting a rival's largest loop.
- **The default win condition for 3+ players is the owner's call.** The
  modes exist in the ruleset: `dominion_permille`, `dominion_hold_ms` and
  `time_limit_ms`. If last core standing stays the default for free-for-all,
  the core may need to be easier to kill.

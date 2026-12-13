# Balance runs

`balance` plays many AI-vs-AI matches headlessly, in parallel:

```
cargo run --release --bin balance -- --seeds 1024 --rotate all
cargo run --release --bin balance -- --size 24 --players 4 --seeds 64 --rotate all --dominion 350:30 --limit 1200
cargo run --release --bin balance -- --mode endless          # no stalemate breaker
cargo run --release --bin balance -- --stall 120:180         # stall 2 min, sudden death 3 min
```

`--mode` picks a win preset (`last`, `dominion`, `timed`, `endless`); the
other win flags adjust it.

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

## Open

- **The 4-player stall is mostly the AI.** Its sappers spread over three
  rivals instead of focusing one core, and riggers repair faster than
  scattered damage lands. Next AI steps:
  - focus fire on the weakest neighbour;
  - escort sappers with lancers;
  - prefer cutting a rival's largest loop.
- Sudden death could change the rules as well as start a clock (for
  example, cores drain faster), to make knockouts likelier before it ends.
  Not done: the owner asked for territory to decide it.

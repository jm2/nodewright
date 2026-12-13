# 0010: No fixed player limit; 16+ players at launch

- **Status:** accepted (owner requirement, 2026-12-12)

## Context

The original supports up to 10 players in custom games (1 human and 9 AI)
and 8 in network play, on boards up to 32×32. The owner wants at least 16
players from the start, on larger maps.

## Decision

- Player ids are `u16` throughout `sim` and `proto`, with no fixed-size
  arrays per player.
- Board dimensions are `u16` each. The target is 256×256 at 60 Hz.
- Claim detection is incremental: re-check only around changed nodes.
- Colours are generated (perceptually spaced) and paired with patterns, so
  players stay distinguishable past 8.
- Lobbies, the minimap and the HUD must work with 16+ players: the HUD lists
  standings compactly and sorts them, rather than giving each player a fixed
  slot.
- A load test (16 AI players on 256×256) runs in CI on the headless server,
  and its tick time is tracked.

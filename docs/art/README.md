# Art direction sketches

These are concept sketches, not game assets. The live sketch canvas, which the
owner can see, has four boards:
- **A:** luminous tabletop.
- **B:** living miniature.
- **C:** sci-fi frontier.
- **D:** luminous tabletop with 3D units. This is the current direction; see
  [design.md §6](../design.md).

`sketch_d.py` generates board D. It is a tiny flat-shaded 3D renderer in plain
Python that writes SVG, with faceted models, two lights, back-face culling,
painter's sorting and cast shadows. Treat its numbers as the reference for the
real client:
- palette;
- light directions;
- camera framing;
- rough model proportions for cores, node masts and drones.

```
python3 docs/art/sketch_d.py out.dc.html --svg-only preview.svg
```

The `.dc.html` output is a page for the sketch canvas. The SVG is a plain
image.

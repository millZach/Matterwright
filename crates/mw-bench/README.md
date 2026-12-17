# mw-bench

Measure [modeling memory and edit speed](../../docs/plan.md#memory-and-edit-speed) on Windows or Linux.
Build both binaries together. Set `BLENDER` to a Blender executable or pass `--blender PATH`.
Omit both for engine-only measurements. The benchmark never renders.

```sh
cargo build --locked --release -p mw-cli -p mw-bench
cargo run --locked --release -p mw-bench -- run --out output/trial
cargo run --locked --release -p mw-bench -- report output/trial/result.json
```

Use a fresh output folder for `result.json` and `table.md`. The last command recreates the table
on stdout. The JSON includes individual revisions and local hardware metadata. Review it before sharing.
The version, profile and checkout HEAD identify the benchmark at run time. We assume the sibling
`mw` matches them. With `--mw PATH` the engine version, profile and revision are unknown.
Use `--only one --only small` to select workloads, `--repeats 1` for one pass and `--scale 0.2` for
a quick trial. Scale multiplies subdivision levels and gauge edit count, rounding down with a minimum
of one. Idle has no geometry to reduce. Defaults are five repeats at scale one.

## Method

Each repetition uses fresh processes and stores. The OS file cache may stay warm. Fix every
workload before a full run, report all of them and explain any later change. Idle uses a local
`reference` request and an empty factory-started Blender scene. Each `mw serve` run starts a
helper. Edits name their parent. The one-shot column uses `mw run`. Both save revisions and
measure each changed selected mesh. They answer unchanged selected parts from
[stored measurements](../../docs/adr/0024-stored-measurements.md) without loading them (three on
a Four edit). Blender retains unchanged evaluated objects in memory. Data reads the evaluated mesh
directly. Copy uses `to_mesh()` and clears it after each object. Both warm clocks stop at a
complete reply line, before JSON decoding. Every peak includes idle RAM.

- **One** subdivides a closed 6 × 6 × 18 box grid of 504 quads at level 5. The revision moves
  the top group by (0.5, −0.25, 0.75). Both engines get the same indexed cage.
- **Four** places independent cages eight units apart before subdivision and edits only the first.
- **Selective** requests just that part with `parts` or `--part`. Blender keeps three level-zero cages.
- **Small** increases the [gauge](../../examples/gauge.mw) grip width by 0.125 mm per edit for
  20 edits. Blender uses a Manifold Boolean for the frame. Both keep its geometry unchanged.

After timing, compare the server and one-shot bytes for each selected part of the final revision.
Check those parts against both Blender paths in every repetition. Use Catmull-Clark limit
positions, quality 3, smooth boundaries and no creases. Require equal counts and a worst nearest
vertex distance in either direction within 5e−7 of the evaluated part’s bounding-box diagonal.
The Boolean frame allows different flat tessellations with matching vertices, area and volume.
Use the lower Blender median for the peak RAM target. See [the decision](../../docs/adr/0022-benchmarks.md).
Server tree peaks are estimates. Windows reads final counters after timing. A missing concurrent
sample or exit counter makes the peak incomplete, as are modeled mw peaks on Linux and in
unversioned files. We withhold the RAM verdict in these cases. Estimates above idle use independent medians.

## Measurement

This project measured release builds at checkout `589dc79` on one Windows laptop with no other
build or test running. A file-sync client was using about one processor core shortly before the
run. Blender was faster on every warm build and edit: about ten times on the large-mesh edits and
about a hundred times on the gauge edits. Only the gauge met the proposed 100 ms revision target.
The server evaluates parts in sequence, so the four-object peak does not represent four evaluated
meshes resident together. Above idle, One cost mw an estimated 55.83 MiB against 45.28 MiB in
Blender, by independent medians. No workload changed after the first full run. The engine did:
with stored measurements the median Four edit fell from 691 ms on a busier machine to 151 ms.

2026-12-17 · windows · benchmark build 0.1.0 release · benchmark checkout 589dc791405ac559f3ff7963543d33e953d082d2 · mw version, profile and revision assumed to match the benchmark · repetitions 5 · scale 1 · Blender 5.2.0 LTS

Median (minimum–maximum). Start is cold to ready. Build and edit use warm processes except for **mw run**, which includes launch and exit on every call. Its start cell is OS spawn time only. Edit pools all revisions.

| Work | Metric | mw serve | mw run | Blender data | Blender copy |
| --- | --- | ---: | ---: | ---: | ---: |
| Idle | Peak MiB | 4.88 (4.87–4.88) | — | 168.46 (168.25–169.04) | — |
| Idle | Waiting MiB | 4.82 (4.82–4.84) | — | 168.46 (168.25–169.04) | — |
| Idle | Start ms | 8.35 (5.84–144.98) | — | 587.01 (459.71–799.24) | — |
| One | Peak MiB | 60.71 (60.71–60.73) | 54.95 (54.93–54.95) | 213.74 (213.63–217.48) | 213.88 (213.67–217.87) |
| One | Waiting MiB | 5.38 (5.37–5.38) | — | — | — |
| One | Start ms | 7.34 (4.90–12.49) | 1.74 (1.39–3.54) | 693.51 (481.47–828.24) | 590.88 (441.95–950.43) |
| One | Build ms | 212.73 (151.55–234.09) | 145.42 (141.00–196.48) | 15.24 (14.67–19.02) | 15.37 (14.51–20.59) |
| One | Edit ms | 164.14 (135.07–201.69) | 147.80 (126.78–265.39) | 14.03 (12.15–17.52) | 13.22 (9.97–22.06) |
| Four | Peak MiB | 60.73 (60.71–60.74) | 54.99 (54.98–55.00) | 316.46 (316.29–316.56) | 316.79 (316.45–316.87) |
| Four | Waiting MiB | 5.37 (5.36–5.38) | — | — | — |
| Four | Start ms | 6.61 (5.32–8.24) | 1.78 (1.46–2.86) | 485.06 (437.71–755.72) | 582.64 (489.58–661.27) |
| Four | Build ms | 648.31 (517.90–915.31) | 581.41 (505.53–606.50) | 55.57 (51.51–78.93) | 67.38 (53.05–72.74) |
| Four | Edit ms | 150.52 (140.89–232.15) | 137.21 (129.54–153.57) | 14.84 (12.75–22.20) | 17.71 (12.88–25.67) |
| Selective | Peak MiB | 60.73 (60.72–60.76) | 54.94 (54.93–54.95) | 214.34 (214.20–218.21) | 214.61 (214.40–218.03) |
| Selective | Waiting MiB | 5.38 (5.37–5.38) | — | — | — |
| Selective | Start ms | 5.22 (4.74–6.27) | 1.74 (1.44–3.00) | 457.92 (430.38–486.63) | 514.80 (429.26–629.16) |
| Selective | Build ms | 149.68 (147.24–183.69) | 134.78 (131.76–153.93) | 16.95 (15.46–20.70) | 16.65 (16.04–17.55) |
| Selective | Edit ms | 133.27 (125.28–147.98) | 143.40 (123.88–251.36) | 13.31 (12.79–14.69) | 13.15 (12.18–13.89) |
| Small | Peak MiB | 11.80 (11.79–11.82) (incomplete) | 6.30 (6.27–6.31) | 180.85 (180.47–181.04) | 180.83 (180.52–181.39) |
| Small | Waiting MiB | 5.49 (5.47–5.52) | — | — | — |
| Small | Start ms | 7.64 (6.21–9.25) | 2.56 (1.60–4.72) | 502.20 (442.52–643.96) | 540.58 (454.95–549.25) |
| Small | Build ms | 22.96 (21.25–28.16) | 18.57 (16.40–20.99) | 2.85 (2.82–3.55) | 2.59 (2.21–2.81) |
| Small | Edit ms | 13.94 (9.10–43.26) | 13.46 (7.90–18.13) | 0.15 (0.04–0.44) | 0.13 (0.05–0.49) |

- Idle under 50 MiB **met**.
- **One** Both engines produced 516098 vertices and 516096 faces. Worst distance 1.729e-7 diagonals. Server tree estimate 28.4% of Blender peak, half-RAM target **met**. Median revision under 100 ms **missed**.
- **Four** Worst distance 2.444e-7 diagonals. Server tree estimate 19.2% of Blender peak, half-RAM target **met**. Median revision under 100 ms **missed**.
- **Selective** Worst distance 1.729e-7 diagonals. Server tree estimate 28.3% of Blender peak, half-RAM target **met**. Median revision under 100 ms **missed**.
- **Small** Worst distance 9.840e-9 diagonals. Server tree estimate 6.5% of Blender peak based on incomplete readings. Half-RAM verdict withheld. Median revision under 100 ms **met**.

Sampling at a requested 1 ms interval never saw 63 of 105 Small helpers and had no concurrent sample
for 36 more. Working sets can count shared pages twice. Timings include communication and OS scheduling.
They do not isolate subdivision speed or predict rendering, scene quality or sustained throughput.

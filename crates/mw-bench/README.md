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

Each repetition uses fresh processes and stores. The OS file cache may stay warm.
Idle uses a local `reference` request and an empty factory-started Blender scene.
Each `mw serve` run starts a helper. Edits name their parent. The one-shot column uses `mw run`.
Both save revisions and measure each changed selected mesh. They answer unchanged selected
parts from [stored measurements](../../docs/adr/0024-stored-measurements.md) without loading
them (three on a Four edit). Blender retains unchanged evaluated objects in memory. Data reads
the evaluated mesh directly. Copy uses `to_mesh()` and clears it after each object.
Both warm clocks stop at a complete reply line, before JSON decoding. Every peak includes idle RAM.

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

## Provisional shared-machine measurement

This project measured release builds at checkout `75ee978` on a shared Windows laptop.
This run predates exit readings and checked only server geometry against Blender. All modeled
mw peaks below are incomplete. We withhold all four RAM verdicts pending a quiet-machine run.

Blender was faster on every warm edit. The gauge met the proposed routine revision target.
The large subdivision edits exceeded 100 ms. The server evaluates and measures parts in sequence,
so the four-object peak does not represent keeping four evaluated meshes resident together.

2026-12-17 · windows · benchmark 0.1.0 release · matching mw assumed · repetitions 5 · scale 1 · Blender 5.2.0 LTS

Median (minimum–maximum). Start is cold to ready. Build and edit use warm processes except for **mw run**, which includes launch and exit on every call. Its start cell is OS spawn time only. Edit pools all revisions.

| Work | Metric | mw serve | mw run | Blender data | Blender copy |
| --- | --- | ---: | ---: | ---: | ---: |
| Idle | Peak MiB | 4.88 (4.87–4.89) | — | 168.94 (168.55–169.07) | — |
| Idle | Waiting MiB | 4.83 (4.82–4.84) | — | 168.94 (168.55–169.07) | — |
| Idle | Start ms | 8.69 (5.62–12.70) | — | 575.87 (516.16–671.42) | — |
| One | Peak MiB | 60.66 (60.64–60.68) | 54.95 (54.93–54.96) | 213.73 (213.59–213.93) | 213.98 (213.85–214.04) |
| One | Waiting MiB | 5.37 (5.36–5.38) | — | — | — |
| One | Start ms | 7.30 (5.72–8.69) | 1.94 (1.47–3.99) | 562.04 (482.91–628.66) | 547.83 (511.64–735.65) |
| One | Build ms | 215.74 (208.74–265.86) | 198.13 (191.22–246.48) | 15.56 (14.98–20.04) | 16.83 (15.71–21.11) |
| One | Edit ms | 197.38 (191.84–201.64) | 204.44 (182.63–232.58) | 13.12 (12.58–14.16) | 14.13 (12.92–17.61) |
| Four | Peak MiB | 60.70 (60.67–61.41) | 54.98 (54.97–55.42) | 316.66 (316.49–316.91) | 316.66 (316.58–316.93) |
| Four | Waiting MiB | 5.36 (5.36–5.38) | — | — | — |
| Four | Start ms | 6.31 (5.97–9.29) | 1.69 (1.49–3.18) | 559.49 (466.76–603.85) | 595.00 (555.84–754.84) |
| Four | Build ms | 803.26 (765.40–1057.36) | 793.45 (720.25–859.99) | 58.14 (53.20–63.08) | 65.77 (53.63–75.99) |
| Four | Edit ms | 691.19 (646.11–722.03) | 693.23 (650.02–748.76) | 13.08 (12.69–14.56) | 13.80 (11.61–18.20) |
| Selective | Peak MiB | 60.71 (60.70–60.73) | 54.96 (54.94–54.98) | 214.65 (214.42–218.12) | 214.72 (214.46–215.05) |
| Selective | Waiting MiB | 5.38 (5.37–5.40) | — | — | — |
| Selective | Start ms | 6.68 (5.21–7.58) | 1.79 (1.48–3.35) | 527.12 (463.82–831.87) | 536.16 (482.99–739.38) |
| Selective | Build ms | 237.91 (212.61–252.01) | 202.24 (188.79–226.85) | 18.14 (16.26–24.42) | 17.79 (16.23–18.16) |
| Selective | Edit ms | 196.85 (183.74–206.73) | 195.18 (178.67–242.68) | 14.05 (12.58–17.23) | 13.73 (12.09–14.10) |
| Small | Peak MiB | 11.77 (11.03–11.78) | 5.68 (5.68–5.70) | 180.52 (180.19–180.79) | 180.45 (180.35–180.90) |
| Small | Waiting MiB | 5.49 (5.44–5.51) | — | — | — |
| Small | Start ms | 6.81 (5.64–8.68) | 2.31 (1.34–3.71) | 490.28 (459.40–759.36) | 493.86 (449.42–665.19) |
| Small | Build ms | 17.64 (10.96–30.43) | 13.61 (10.89–19.81) | 2.98 (2.58–4.00) | 2.68 (2.32–3.41) |
| Small | Edit ms | 10.19 (7.23–79.77) | 10.12 (7.07–17.19) | 0.08 (0.05–0.72) | 0.11 (0.05–0.49) |

- Idle under 50 MiB **met**.
- **One** Both engines produced 516098 vertices and 516096 faces. Worst distance 1.729e-7 diagonals. Server tree estimate 28.4% of Blender peak based on incomplete readings.
- **Four** Worst distance 2.444e-7 diagonals. Server tree estimate 19.2% of Blender peak based on incomplete readings.
- **Selective** Worst distance 1.729e-7 diagonals. Server tree estimate 28.3% of Blender peak based on incomplete readings.
- **Small** Worst distance 9.840e-9 diagonals. Server tree estimate 6.5% of Blender peak based on incomplete readings. Median revision under 100 ms **met**.

The sampler requested 1 ms intervals and missed 94 of 105 Small helpers. Their estimates pair
the helper’s earlier peak with pre-request server memory. See the decision for the tree calculation.

Working sets can count shared pages twice. These timings include communication and OS scheduling.
They do not isolate subdivision speed or predict rendering, scene quality or sustained throughput.

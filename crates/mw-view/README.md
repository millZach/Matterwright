# mw-view

Open a link, turn the model and tap a surface. Zoom keeps the spot under your pointer
or between your fingers. Drag to turn around that spot. **Reset view** fits the model
and restores the center of rotation. Switch on **Facets** to see the flat triangles
of a smooth surface. The page saves each note and picture immediately. Tap a pin
or anywhere on its note card to return to the saved view. Covered pins look faint
but still respond to a tap. Before and After share the view and keep earlier pins in
place. In After, a pin under its own part's new surface stays solid from the side you
marked unless another part blocks it. Answer Fixed or Still wrong, or tap the newer
version to add a note.

```sh
mw review <revision>
mw pins <revision> --wait 30
mw review <new> --before <revision>
mw pins <new>
mw review --stop
```

## Host interface

These are design choices. See [the engine](../mw-engine/README.md) and
[decision 0026](../../docs/adr/0026-review-viewer.md).

- Write a verified GLB to `model_path(root, id)`. Call `describe` to publish
  the units, bounds and size for each part. The file states its scale and the page undoes it.
  A unit label that GLB export does not know is carried one to one.
- Only the review GLB uses a fixed smoothing angle of 30 degrees. Creases and sharper
  bends stay crisp. Facets starts off and applies to both revisions. The shader takes
  screen derivatives of view-space position for flat shading without another buffer.
  A tap always records the geometric normal from the triangle's three corners.
- Zoom multiplies depth to the picked surface down to 1/256 of the joint bounds'
  radius. At the chosen 35-degree field of view even a detail one hundredth of the
  diagonal can fill the view, with room to inspect its edges. The pivot stays at the
  same pixel when turning. Recalling a close note uses its point as the pivot.
  Background zoom stops at 1.06 radii from the center plane or stays put if already
  closer. Zoom out stops at 100 radii.
- Keep multisampling and hardware depth at every zoom. Draw the fitted view once.
  At close range draw overlapping slices from far to near, clearing only depth.
  The nearest plane is 2⁻²³ radii (1/32,768 of the zoom stop), about the spacing
  of float32 positions at unit scale. A surface nearer than that can be clipped.
- Draw both sides of every triangle, including where a closed shell crosses itself.
  Software WebGL can show a faint dark line along an outline. In this project's
  nine views of a thin disk, at most 831 pixels (0.13% of the canvas) differed
  from a front-only draw on SwiftShader, compared with two on D3D11. The check
  counts a pixel when any RGB channel differs by more than 10 out of 255.
- `start` launches or reuses a server and returns a URL and process ID. `serve` runs
  inside that child. The default is loopback on a free port. To change the binding,
  `stop` first, then pass `--address <ip:port>`. With a wildcard IP the URL uses loopback.
  Protect remote traffic separately. Anyone with a link can read its models and change
  its notes. Each link has a random 192-bit token. Stop or 30 idle minutes expire all links.
  A server that is stopping finishes its open requests first. `start` waits up to ten
  seconds for that before it launches the next one.
- `records` reads the project snapshot and includes source pins for checking answers.
  Positive waits poll every 50 ms until the selected records change or time expires.
  The request returns the full current lists in save order, including on timeout.
  Pin numbers increase across the project. A new answer replaces the previous answer
  for that pin and newer revision. Removing a note removes its picture and answers.
  Removal still works if the picture is already gone.
- A pin has `number`, `revision`, `part`, `point`, `normal`, `camera`, `note` and the
  project-relative `picture`. Camera fields are `eye`, `target`, `up`, `vertical_fov_degrees`
  and canvas `size` in pixels. Positions use scene units and +Z up. The engine adds
  `nearest` and `distance` from the named mesh. The view, normal and picture are user evidence.
- An answer has `pin`, `before`, `revision`, `answer` (`fixed` or `still wrong`), `distance`
  and `missing`. A missing part has null distance. Only notes made on the requested
  revision appear in its `pins` list.
- Keep the project private. Under `review/`, `pins.json` and the numbered PNGs are durable.
  The server writes or deletes the picture before replacing the JSON by rename. A crash
  during creation can leave an orphan picture. A crash during removal can leave a note
  without its picture. Each write reads and replaces the complete list. The generated GLBs
  and descriptions persist on disk. Server state contains live tokens until shutdown.
- The page uses relative URLs. GET routes are the page, `scene`, `model`, `before`,
  `pins` and `picture?pin=<number>`. POST `pin` takes one UTF-8 note JSON line, LF and
  PNG bytes. Limits are 4,000 characters and 2 MiB per picture. The server checks PNG
  framing without decoding pixels. POST `remove` takes a JSON `pin` number and POST
  `answer` takes `pin` and `answer`. The HTTP subset uses Content-Length and closes
  after one request. It answers eight connections at a time and leaves further ones
  waiting in the listen queue. A client has eight seconds to send its request, and
  four seconds for any single pause. A slower one gets status 408.
- Run `node crates/mw-view/selftest.cjs` for the page arithmetic. For real clicks and
  screenshots use the optional [Edge driver](../../tools/review_drive.py).
  It defaults to SwiftShader. Pass `--angle d3d11` for native Windows graphics.

## Calculated depth steps

Let R be the joint bounding radius. These examples put the inspected point at
the center, at depth d, with the farthest possible surface at d + R. For a
perspective range [n, f] the local step at z is approximately
`z² (1/n − 1/f) / (2^bits − 1)`. Values below are calculated in parts per million
of z, excluding rounding during vertex transformation and rasterization.

| Example d | 24 bits at d | 24 bits at d + R | 16 bits at d | 16 bits at d + R |
| --- | ---: | ---: | ---: | ---: |
| Fitted, 3R | 0.045 | 0.060 | 11.6 | 15.5 |
| Middle, R/10 | 0.185 | 2.04 | 183 | 119 |
| Stop, R/256 | 0.469 | 1.86 | 115 | 107 |

## Measurements

### Drawing both sides

This project measured Windows release builds before (`937ab27`) and after
restoring both sides on closed shells. These are medians across three fresh
1280 × 800 Edge launches per build on one laptop using D3D11. Working sets
in MiB count shared pages in each process. Each model was open alone before
adding notes. Turns used ten pins and 35 frames after five warmup frames.

| Page | Browser before → after | Server before → after |
| --- | ---: | ---: |
| Empty tab | 405.02 → 407.31 | — |
| Plug gauge | 439.58 → 442.54 | 6.75 → 6.78 |
| Benchmark One, 516,096 faces | 525.59 → 525.17 | 6.75 → 6.77 |

| Turn | Redraw callback in ms | Frame interval in ms |
| --- | ---: | ---: |
| Plug gauge fitted | 0.70 → 0.80 | 16.70 → 16.65 |
| Plug gauge at stop | 0.80 → 0.70 | 16.70 → 16.70 |
| One fitted | 0.90 → 0.80 | 16.70 → 16.70 |
| One at stop | 0.90 → 0.80 | 16.70 → 16.70 |

Preparing One and starting the server took 926.0 → 795.0 ms and peaked at
144.99 → 144.97 MiB. Working sets and timings vary with system load.

### Earlier multisampled depth

This project compared Windows release builds `cc2ae53` and `937ab27` on one
laptop. Each value is the median of three fresh 1280 × 800 Edge launches
using D3D11. Browser working sets in MiB count shared pages in every
process. Each model was open alone before adding notes.

| Page | Browser before → after | Server before → after |
| --- | ---: | ---: |
| Empty tab | 407.55 → 404.65 | — |
| Plug gauge | 442.13 → 439.69 | 6.76 → 6.76 |
| Benchmark One, 516,096 faces | 525.04 → 523.14 | 6.75 → 6.74 |

Preparing One and starting the server took 815.5 → 869.0 ms and peaked at
144.98 → 145.00 MiB. Browser memory and timings vary with load.

Each turn with ten pins measured 35 frames after five warmup frames. Median
frame intervals were 16.70 ms in all four comparisons. Redraw callbacks on
the gauge took 0.70 → 0.70 ms fitted and 0.80 → 0.70 ms at the zoom stop.
On One they took 0.90 → 1.00 ms fitted and 0.90 → 1.30 ms at the stop.

In a separate GPU timer run at the stop, the first slice on One took a median
92 µs for 1,032,192 triangles. The next took 14 µs for 2,048 triangles. A third
ran on four of 35 frames and took 4 µs for 256 triangles. Block bounds let
the renderer skip the rest. GPU timings exclude pin handling and compositing.

### Earlier logarithmic depth at contact edges

This project compared the depth change with `d8f6ead` on one Windows laptop. These
are medians across three fresh Edge launches per release build with software WebGL.
Working sets in MiB include shared pages in each process, measured before adding
notes. Times in ms are medians for fitted turns with ten pins, 35 frames per run.

| Page | Browser before → after | Server before → after | Redraw before → after | Frame interval before → after |
| --- | ---: | ---: | ---: | ---: |
| Empty tab | 449.04 → 451.33 | — | — | — |
| Plug gauge | 518.55 → 500.34 | 6.76 → 6.76 | 1.20 → 1.30 | 29.05 → 29.20 |
| Benchmark One, 516,096 faces | 653.14 → 622.71 | 6.74 → 6.75 | 1.70 → 1.50 | 339.15 → 264.15 |

Preparing One and starting the server took 1,096.3 ms before and 898.2 ms after,
with a peak of 144.98 MiB both times. Timings varied with system load. In two
additional turns starting close to One, median frame intervals were 219.40 and
231.15 ms before, 221.05 and 228.10 ms after.

### Close zoom and smooth shading

This project measured Windows release builds before (`5dce3c2`) and after close
zoom and smooth shading. Each column shows the median of three fresh headless Edge
launches with software WebGL on one laptop. Working sets in MiB count shared pages
in every process. Each model was open alone, before notes, in the order shown.

| Page | Browser before | Browser after | Server before | Server after |
| --- | ---: | ---: | ---: | ---: |
| Empty tab | 446.14 | 455.28 | — | — |
| Plug gauge | 542.20 | 548.91 | 6.75 | 6.75 |
| [Benchmark One](../mw-bench/README.md), 516,096 faces | 677.43 | 612.33 | 6.72 | 6.74 |

For One, preparing the review GLB took 823.1 ms before and 1,144.6 ms after.
The one-shot process peaked at 97.46 and 144.97 MiB respectively. This includes
launch, mesh evaluation, writing, verification and server startup. The extra peak
ends when that process exits. The server working set excludes it.

Turning with ten pins, the median redraw callback took 1.1 ms before and 1.3 ms
after on the gauge, and 1.4 ms before and 1.8 ms after on One. Median frame intervals
including painting and input rose from 24.55 to 29.10 ms and 276.45 to 342.20 ms
respectively. Timing varied with system load. One's new frame intervals ranged
from 252.25 to 377.70 ms across runs. The browser figures also vary with prior
activity and graphics backend.

### Earlier measurements

This project measured a release build on one Windows laptop with one dedicated headless
Edge instance using software WebGL. The table sums the browser processes, including
shared pages in every working set. Each model was open alone, before adding notes.

| Page in order | Server working set | Browser working set | Browser private bytes |
| --- | ---: | ---: | ---: |
| Empty tab | — | 456.20 MiB | 287.32 MiB |
| Plug gauge | 6.63 MiB | 552.48 MiB | 443.61 MiB |
| [Benchmark One](../mw-bench/README.md), 516,096 faces | 6.60 MiB | 672.14 MiB | 513.37 MiB |

For One the page reported 284.8 ms from navigation to the second animation callback
after drawing, an estimate of time to first picture. Reading ten distinct pins took
1,041.9 ms wall time including process launch. The highest observed process peak working
set was 58.27 MiB. These are individual runs. Browser memory and startup vary with
graphics backend, viewport and prior activity.

This project measured three fresh Edge launches before and three after adding covered
pins and pointer zoom. Median browser working sets changed from 453.53 to 453.58 MiB
for the empty tab, 519.46 to 503.08 MiB for the gauge and 680.46 to 679.45 MiB for One.
Each change was smaller than the spread between runs. In the same tests, median
redraw time in the page script while turning with ten pins rose from 1.1 to 1.4 ms
on the gauge and from 1.2 to 2.2 ms on One. The block bounds on One use an estimated
94.5 KiB.

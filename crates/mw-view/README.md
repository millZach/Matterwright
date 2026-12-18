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
- Zoom scales the depth to the picked surface. The chosen minimum is 1/256 of
  the joint bounding radius. At a 35-degree field of view even a detail one hundredth of the diagonal can fill
  the view, with room to inspect its edges. The pivot stays at the same pixel
  when turning. Recalling a close note uses its point as the pivot.
  Background zoom stops at 1.06 radii from the center plane or stays put if already
  closer. Zoom out stops at 100 radii.
- Keep multisampling and hardware depth at every zoom. Draw the fitted view once.
  At close range draw overlapping slices from far to near, clearing only depth.
  The nearest plane is 2⁻²³ radii (1/32,768 of the zoom stop), about the spacing
  of float32 positions at unit scale. A surface nearer than that can be clipped.
- Draw both sides of every triangle, including where a closed shell crosses itself.
  Software WebGL can show a faint dark line along an outline. In this project's
  nine views of a thin disk on `7d378ce`, at most 831 pixels (0.13%) differed
  from a front-only draw on SwiftShader, compared with two on D3D11. The check
  counts a pixel on the 896 × 731 canvas when any RGB channel differs by more
  than 10 out of 255.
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

### Close zoom and smooth shading (`5dce3c2` → `7d378ce`)

This project compared release builds on one Windows laptop. Arrows run from
`5dce3c2` (the viewer before) to `7d378ce` (close zoom, smooth shading and depth ranges). Each value is
the median of three fresh headless Edge launches per build and backend.
We alternated builds at 1280 × 800. D3D11 used the graphics card and
SwiftShader ran in software.

Preparing [Benchmark One](../mw-bench/README.md) (516,096 faces) with smooth
normals raised peak memory by about 48 MiB. That process exits after writing
and verifying the review GLB and starting the server.

| Backend | One preparation (ms) | Preparation peak (MiB) |
| --- | ---: | ---: |
| D3D11 | 868.9 → 979.2 | 97.48 → 145.00 |
| SwiftShader | 1,057.3 → 1,129.5 | 97.45 → 144.99 |

With One open, browser memory fell on both backends. The driver sampled
working sets before adding notes, with each model open alone in the order
shown. Browser totals count shared pages in each process.

| Backend | Page | Browser (MiB) | Server (MiB) |
| --- | --- | ---: | ---: |
| D3D11 | Empty tab | 405.10 → 405.98 | — |
| D3D11 | Plug gauge | 439.28 → 439.50 | 6.74 → 6.78 |
| D3D11 | One | 581.46 → 525.72 | 6.72 → 6.77 |
| SwiftShader | Empty tab | 450.10 → 455.47 | — |
| SwiftShader | Plug gauge | 516.59 → 530.99 | 6.74 → 6.78 |
| SwiftShader | One | 680.60 → 653.25 | 6.73 → 6.77 |

Turn times are in milliseconds with ten pins. Each launch used the median
of 35 redraws after five warmup frames. Redraw measures the page callback.
Frame intervals also include painting and input. Only `7d378ce` supports the
close view, so the last two columns show that build alone.

| Backend | Model | Fitted redraw | Fitted interval | Stop redraw | Stop interval |
| --- | --- | ---: | ---: | ---: | ---: |
| D3D11 | Plug gauge | 1.10 → 1.40 | 16.70 → 16.70 | 0.90 | 16.70 |
| D3D11 | One | 1.30 → 1.10 | 16.70 → 16.70 | 1.30 | 16.60 |
| SwiftShader | Plug gauge | 1.30 → 1.50 | 27.75 → 29.25 | 1.30 | 34.60 |
| SwiftShader | One | 1.40 → 1.40 | 264.55 → 265.65 | 1.80 | 278.80 |

To repeat one launch, run the [Edge driver](../../tools/review_drive.py)
with `--large <benchmark-one.mw> --measure-only` and either `--angle d3d11`
or `--angle swiftshader`. Timings and memory vary with system load.

### Original viewer (`9d25c43`, SwiftShader)

This project measured the release build on one Windows laptop with one dedicated
headless Edge instance at 1280 × 800. The table sums the browser processes, including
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

### Covered pins and pointer zoom (`2e4daaa` → `96ed25e`, SwiftShader)

This project measured three fresh 1280 × 800 Edge launches per release build on
one Windows laptop. Median browser working sets changed from 453.53 to 453.58 MiB
for the empty tab, 519.46 to 503.08 MiB for the gauge and 680.46 to 679.45 MiB for One.
Each change was smaller than the spread between runs. In the same tests, median
redraw time in the page script while turning with ten pins rose from 1.1 to 1.4 ms
on the gauge and from 1.2 to 2.2 ms on One. The block bounds on One use an estimated
94.5 KiB.

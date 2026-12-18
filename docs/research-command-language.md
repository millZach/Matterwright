# Matterwright · Stating computed shapes in the command language

18 December 2026 · Research snapshot · [Current language](adr/0017-command-language.md) · [Plan](plan.md)

**Two decisions are separate.** One is which interfaces to keep. The other is which operations to add, and it helps under every answer to the first. **Add `net` first.** It joins rows of points into faces and would have generated 95% of the faces that agents listed by hand. Step 1 of the experiment has been run for `net`, and [its result](#step-1-result-for-net) is mixed. Try `deform`, which moves vertices by a formula, only if it can restate real deliveries. **Keep both interfaces until the running comparison ends.** If one had to go today, the evidence leans towards keeping Python, with three safeguards.

## Which interfaces to keep

| Rank | Choice | What the evidence supports today |
| ---: | --- | --- |
| 1 | **Both, language unchanged**, until the comparison ends | Each is ahead somewhere. Commands used 20% less time and 19% fewer output tokens on the one dimensioned subject. Python used less of both on the organic and invented subjects matched below. |
| 2 | **Python only, with safeguards** | Python verified 12 of 12 sittings and commands 9 of 11. One of the two misses was an engine time-out ([issue 58](https://github.com/millZach/Matterwright/issues/58)). Python already has loops, functions and formulas. |
| 3 | **A command language that computes** | No trial has tested one. It adds a second way to do what Python does, and every version needs new code and a longer reference. |

**What the comparison will settle.** Whether the short form keeps its lead on other dimensioned subjects, whether commands can finish invented work, and how much one sitting varies from the next. Python only moves to first if Python also matches commands on dimensioned work. A computing language matters only if commands win and agents still compute beside them.

## Which operations to add

These come from the [one registry](adr/0002-one-registry.md), so both hosts can have them.

| Rank | Operation | Evidence | Reach |
| ---: | --- | --- | --- |
| 1 | **`net`** | Bands between neighbouring rows make up 2,013 of the 2,120 faces (95%) in the first scripts of the four complete organic and invented command trials. All 27 meshes in the invented Python source come from one loft function. | Registry only |
| 2 | **`deform`** | Formulas shape every organic Python source, but the two petals also need outlines, tables or a maximum that it cannot state. | New value kind, core and both hosts |
| 3 | **`repeat` with a scale per step** | No delivered source would have used it. | Registry only, new version of `repeat` |

Changes to the command language alone come after these and matter only if commands stay. In order they are arrays by reference, constants and arithmetic, an embedded language, and loops of our own. Arrays by reference stay ahead of constants because every organic command script carries computed arrays, while no command sitting needed linked dimensions.

## An experiment that can fail

Fix issue 58 first, or a dense mesh can spend a sitting again. Change nothing the trials use before [the comparison](plan.md) ends, because it holds the operations constant.

**Step 1. Replay, no model calls.** Rewrite delivered sources by hand and fix the bars now.

- `net` must cut proxy tokens by at least 25% in three of the four command scripts and by 15% in the fourth, with the same faces. Otherwise drop it. The shares of face indices below predict a pass, so the trials are its real test.
- `deform` must restate the point positions of at least two of the three complete organic Python trials to within 0.01 mm, without a table worked out elsewhere. Otherwise drop it and its arms from step 2. On the reading below it may well fail.
- One script must give equal node IDs and equal mesh bytes on both CI systems. If the bytes differ, pin the maths before any trial.

**Step 2. Trials.** Four arms: commands as they are, commands with `net`, commands with `net` and `deform`, and Python with both. New briefs, neither the petal nor the tooth. A pair is the same brief, model and repeat in two arms. An arm wins a pair if it verifies both sittings and its partner does not, or if both verify and it uses fewer output tokens. Any other pair is no win.

| | Small: can stop the idea | Large: can support a decision |
| --- | --- | --- |
| Briefs | Branching organic, invention in words | The same, plus an assembly with a hole circle |
| Size | 2 briefs, 4 arms, 2 models, 1 repeat | 3 briefs, 4 arms, 2 models, 3 repeats |
| Trials | 16 (32 sittings) | 72 (144 sittings) |
| Hours (estimate from mean sitting times here) | About 6, at most 11 | About 20, at most 48 |
| An added operation passes if | It wins 3 of 4 pairs against the arm without it, median output tokens fall by 20% or more, and 3 of 4 sources use it unprompted | It wins 10 of 12 organic and invented pairs, median tokens fall by 20% or more, no more sittings fail, and the assembly's median tokens rise by 10% at most |
| Python against commands with both | Reported, no verdict | The same 10 of 12 rule in either direction. Otherwise no difference is shown. |

**What the small one cannot show.** With no real difference an arm still wins three of four pairs 31% of the time, so a pass only earns the large run. It says nothing about dimensioned work, the spread between repeats or which interface is better. In the large run the same chance is 2% per comparison. Three briefs still cannot speak for all subjects. Report each arm's guide length, since a longer guide is part of what is tested.

### Step 1 result for `net`

**As sketched, `net` misses the bar. The form that was built meets it, and that form was shaped on the same scripts.** On 18 December 2026 this project rewrote six delivered command scripts with `net` and counted proxy tokens. For each `mesh`, a program chose the `net` settings that generate the most of its faces and proved by coordinates that the rewritten statements give the same oriented faces. No model was involved. Each rewrite and its original then ran through an engine build that has [the operation](../crates/mw-geom/README.md), and their GLB exports were compared triangle by triangle.

| Script | Proxy tokens | Fewer with rows only | Fewer with `rows` and `faces` | Faces stated by one `net` per `mesh` | Export equals the original |
| --- | ---: | ---: | ---: | ---: | --- |
| Petal, Gemini 4 Neon | 6,787 | 37.7% | 37.7% | 256 of 256 | Yes |
| Tooth, GPT-6.3-Astra | 40,517 | 32.2% | 32.2% | 1,298 of 1,342 | Yes |
| Tooth, Gemini 4 Neon | 9,600 | 22.1% | 30.4% | 296 of 344 | Yes |
| Invented subject, Gemini 4 Neon | 6,896 | 22.2% | 22.2% | 178 of 178 | One part of two |
| Petal, GPT-6.3-Astra, excluded trial | 21,398 | 38.1% | 38.1% | 816 of 816 | Yes |
| Manatee, Gemini 4 Neon, sat after the bar was set | 4,414 | 0.6% | 5.3% | 24 of 167 | Yes |

- **The bar names the first four scripts.** "Rows only" is the sketch under [`net`](#net) below. Faces it cannot state stay in a second `mesh`, and both pieces pass through `join` and `weld`. Two scripts reach 25% and two stop at 22%, so it misses.
- **The built form meets it.** `rows` and `faces` keep points after the rows and listed faces in the same statement. Three scripts reach 25% and the fourth 22%. This form was added after the first count, on these scripts, so the pass is fitted and proves little.
- **The one script written after the bar was set gains almost nothing.** Its cage is a single mesh whose rows change width, which one `net` cannot state.
- **Face counts are for the best single `net` per `mesh`.** They can be lower than the shares under "What the records say".
- **One export differs.** Five scripts subdivide their cages and export the same triangles as their originals. In the invented script one part keeps the same faces, but `triangulate` then splits its 80 four-sided faces along the other diagonal. It starts from a face's first corner, and `net` fixes that corner. After the unions and cuts that follow, the part differs from the original by 0.02% in volume and 0.007% in area, with equal bounds.

**Not shown.** Whether a model reaches for `net` unprompted, or finishes sooner with it. Step 2 tests that.

## What this project measured

**Twelve trials were complete at 18:50 UTC on 18 December 2026.** Eleven have an initial sitting and a revision and one stopped after its initial sitting, so this covers 23 sittings. Four trials are measured (one dimensioned locator), six are organic (a tooth and a petal) and two are invented (one subject, Gemini 4 Neon). Two organic trials were invalid and are excluded, one per interface, both from GPT-6.3-Astra. Every cell is one repeat. Nothing here is a significance claim.

| This project measured | Measured, commands | Measured, Python | Organic, commands | Organic, Python | Invented, commands | Invented, Python |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Sittings | 4 | 4 | 6 | 6 | 1 | 2 |
| Verified | 4 | 4 | 5 | 6 | 0 | 2 |
| Sitting time, seconds | 37–341 | 60–409 | 354–1,200 | 122–633 | 1,200 | 459–885 |
| Output tokens, reasoning included | 731–36,053 | 1,500–44,359 | 20,859–76,299 (one missing) | 3,448–78,672 | 148,094 | 49,935–98,514 |
| Whole source, characters | 380–441 | 3,289–12,398 | 11,541–66,253 | 9,549–22,660 | 12,238 | 30,262–30,760 |
| Modelling part, characters | 380–441 | 914–1,719 | 11,541–66,253 | 6,749–13,033 | 12,238 | 25,403–25,487 |
| Delivered triangles | 780–2,060 | 784–2,060 | 8,192–173,568 (5 files) | 5,824–221,184 | none delivered | 2,720 |
| Engine runs / failed | 11 / 0 | 37 / 0 | 35 / 2 | 56 / 1 | 26 / 0 | 29 / 0 |
| Peak memory of an engine run, MiB: median (range) | 6.6 (5.9–6.8) | 21.1 (20.5–23.3) | 6.6 (5.2–88.3) | 25.8 (20.2–244.4) | 7.5 (6.1–7.9) | 23.3 (21.8–25.2) |
| Peak memory of a sitting, MiB | 24.1–61.5 | 39.7–60.1 | 24.2–88.3 | 46.0–544.7 | 31.9 | 55.1–57.6 |

**Source size is not a fair comparison. Use time and output tokens.** The [trial kit](../eval/trials/README.md) runs and exports a script itself, while a Python file must do that and often carries its checks too. This project split each Python file by top-level block. Cameras, sheet options, checks, `run`, export, printing and command-line code count as the rest. Everything else counts as modelling, including comments and imports. The rest is 72–86% of the locator files, 8–42% of the organic ones and 16–17% of the invented ones.

**Triangles.** The grade files hold file sizes and no triangle counts. Command counts come from the engine's export reports. For Python, seven of twelve deliveries have a logged triangle or face count. The other five are inferred from file size, either because it matches a counted file or because the exporter writes 84 bytes per triangle plus a short header when no vertices are shared. Density followed the model and its subdivision level more than the interface: on the petal and the tooth, Gemini 4 Neon delivered 5,824 to 47,104 triangles and Astra 173,568 to 221,184.

**Memory.** The two interfaces are not measured alike. Each command is a fresh process. A Python figure is the peak of the whole script so far, including the interpreter and any sheet or comparison it made earlier. The locator is the fairest pair because its meshes match in size.

The organic columns hold different mixes of model and subject. Only these sets match in model and subject across interfaces.

| Matched totals, this project measured | Commands | Python |
| --- | ---: | ---: |
| Locator, both models: seconds | 587 | 735 |
| Locator, both models: output tokens | 52,161 | 64,659 |
| Tooth and petal, Gemini 4 Neon: seconds | 2,280 | 2,060 |
| Tooth and petal, Gemini 4 Neon: output tokens | 264,948 | 229,828 |
| Invented, first sitting, Gemini 4 Neon: seconds | 1,200, unfinished | 885 |
| Invented, first sitting, Gemini 4 Neon: output tokens | 148,094 | 98,514 |

**How the point data was produced**

| Sittings | Method | Basis |
| --- | --- | --- |
| Locator, commands (4) | No point data. The script states boxes, cylinders and one cut. | Delivered source |
| Locator, Python (4) | Named constants passed to boxes, cylinders and a turned profile. | Delivered source |
| Tooth first sitting and both petal sittings, commands, Gemini (3) | Computed beside the language in shell scripts, rounded to at most four decimals and written in as literals. | Recorded commands and delivered source |
| Tooth revision, commands, Gemini (1) | The earlier literals were kept and edited directly. | Recorded edits |
| Tooth, commands, Astra (2) | Very likely computed beside the language, then patched for the revision. | Inference, below |
| Invented subject, commands, Gemini (1) | Written straight into the file: 154 points and 29 boxes placed one by one. The log shows no calculating command. | Recorded commands and delivered source |
| Tooth and petal, Python (6) | Computed inside the interface from small tables and formulas. | Delivered source |
| Invented subject, Python (2) | Computed from station tables, a spline and formulas. One function lofts rings into all 27 meshes. | Delivered source |

**File size does not show that a model typed the numbers.** Astra's tooth script holds 1,717 points in 66,033 characters, about 40,500 proxy tokens (this project counted). The whole sitting reported 20,859 output tokens, and the file was written five times. Of its coordinates, 491 carry 11 or 12 decimals. The log names a code tool without recording what it ran. The numbers therefore probably came from code. An excluded Astra petal trial shows the same pattern, as this project measured. In its first sitting the script, with an 18 by 49 cage, was written whole 11 times while the sitting reported 15,219 output tokens, 5,427 of them reasoning. Beside it were 52 calls to a code tool whose input the log does not record. That cage was therefore computed beside the language too. No sitting shows a dense cage typed out. The invented sitting did write its 154 points directly, all in small hand-shaped meshes.

**What the records say**

- **A third of every organic script is face indices.** They take 33–38% of the proxy tokens in all six organic command scripts and 23% of the invented one. Nearly all the rest is vertices. Python sources build the faces in a loop.
- **The calculation is lost.** The delivered command script keeps the results without the formula. In the Gemini petal revision, the model parsed its own script text to recover the cage before it could edit it. That revision took 673 seconds against 547 in Python. This is one pair.
- **A local edit did not need it.** Both tooth revisions patched a few lines of the existing script. One changed a single scale factor on a named piece and added two face selections.
- **The missing calculation did not stop delivery.** All three organic command trials delivered an accepted shape in the first sitting.
- **The unfinished organic revisions are not evidence against the language.** In both, the model was ready within three minutes and the rest went to a self-intersection test that compares every pair of triangles ([issue 58](https://github.com/millZach/Matterwright/issues/58)). The tooth revision finished its last engine call 45 seconds in and spent the other 19 minutes on one test of 15.1 billion pairs (173,568 triangles). The excluded petal revision ended the same way. Its checks ran 166 seconds in, a test of 87.3 billion pairs (417,792 triangles) then ended without a result after about 14 minutes, and a test of 341 million pairs on a coarser copy (26,112 triangles) was still running when time ran out.
- **The invented sitting failed for another reason.** It reached the limit without exporting a file. Of its 26 engine runs, 17 were small test scripts, mostly looking for the cuts that left self-intersections. Its points were never the obstacle.
- **`net` fits most listed faces, with gaps.** This project tested which listed faces join neighbouring rows of one width. They are all 256 in the Gemini petal, 98% in Astra's tooth, 86% in Gemini's tooth and 81% in the invented script, where end caps make up the rest. The Python petals do not fit a single `net`. One surrounds a square patch with rings. The other adds six points per ring.
- **Changing size came as a table, not a factor.** The invented command script has 29 boxes in 27 sizes and four shards that share a face list but not their proportions. The Python source for the same brief builds ten teeth from a table of seven numbers each, and twelve cutters and four shards by calling a function with different values. A scaling `repeat` would state none of them. A function over a table states all of them.
- **Dimensioned work favours the short form so far.** Commands took less time for both models. The modelling part of the Python files is still 2.1 to 4.5 times longer.
- **One formula would not hold a delivered petal.** Astra's petal source defines 12 functions and has 21 loops or comprehensions. It samples an outline by arc length, applies a table of folds and scales by a maximum over the outline. `deform` covers the height formula and none of the rest.

**What they cannot say.** There is no repeat, and only one dimensioned and one invented subject, the latter from one model. The two models report tokens differently, so compare interfaces within a model only. The trial kit counted 11,725 characters for the command reference and 11,344 for Python.

## What limits any change

**Anything resolved to numbers needs the same bits everywhere.** [A node identity](adr/0003-recipe-identities.md) hashes floats by their bits. One different last bit gives a new node ID, a new ID for everything built on it and a miss in the [stored measurements](adr/0024-stored-measurements.md).

- Rust documents that `sin`, `cos`, `exp` and `powf` have [non-deterministic precision](https://doc.rust-lang.org/std/primitive.f64.html) that varies by platform and Rust version, and can differ within one execution. It guarantees `sqrt` and `mul_add` to be correctly rounded.
- Python has the same weakness today. CPython's `math` module is [mostly thin wrappers around the platform C library](https://docs.python.org/3/library/math.html). A Python source that calls `sin` can produce different node IDs on Windows and Linux. The saved recipe keeps the numbers, so replaying a stored revision is still exact.
- Sculta-Pipe states the same limit: `sin`, `cos`, `atan2` and `pow` [can differ in the last bit between native and WASM](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/docs/reference/language-and-formats.md#expression-maths).
- Rounding to four decimals hides most such differences. A value beside a rounding boundary can still fall either way.

**Two ways to get stable values.** The [`libm` crate](https://github.com/rust-lang/compiler-builtins/blob/master/libm/README.md) is a pure Rust port, MIT by [its manifest](https://github.com/rust-lang/compiler-builtins/blob/master/libm/Cargo.toml), and already in this project's lock file at 0.2.16 through the Manifold bindings. Its [architecture-specific code](https://github.com/rust-lang/compiler-builtins/blob/master/libm/src/math/arch/mod.rs) covers operations such as `sqrt`, `fma` and rounding. Sine is [ordinary Rust arithmetic](https://github.com/rust-lang/compiler-builtins/blob/master/libm/src/math/sin.rs). Identical results on 64-bit systems are therefore likely. The project does not promise them, so CI must check. [CORE-MATH](https://core-math.gitlabpages.inria.fr/) offers correctly rounded binary64 functions in C under MIT and reports that Houdini 22 uses it. Correct rounding leaves one right answer, so a version change cannot move it.

**One node ID is treated as one mesh.** The [store](../crates/mw-core/src/store.rs) keeps the first mesh written under an ID, [stored measurements](adr/0024-stored-measurements.md) are read by ID, and `compare` calls equal IDs identical. That holds only if every system computes the same bytes. `rotate` (except at quarter turns), `sphere` and `revolve` already hash their parameters and compute sines later, and `sweep` does so when it corrects the roll of a closed path. Their IDs match across systems while the mesh bytes may not. Whether they do has not been measured.

**So a stored formula needs pinned maths as much as a resolved one.** Keeping `deform`'s formula as a parameter keeps the IDs equal. It does not make the meshes equal. If a store or its measurements ever cross systems, unpinned maths would hide a difference behind one ID, where resolved literals would at least give two IDs.

## Prior art

### Modelling languages

| Project | How it states computed shapes | License |
| --- | --- | --- |
| OpenSCAD | [List comprehensions](https://en.wikibooks.org/wiki/OpenSCAD_User_Manual/List_Comprehensions) with `for`, `let`, `if` and `each` build point lists. [Variables](https://en.wikibooks.org/wiki/OpenSCAD_User_Manual/General) hold one value per scope and the last assignment wins, which the manual calls counter-intuitive. | [GPL-2.0](https://github.com/openscad/openscad/blob/master/COPYING) |
| BOSL2 for OpenSCAD | [`vnf_vertex_array`](https://github.com/BelfrySCAD/BOSL2/blob/master/vnf.scad) joins a rectangular array of points into faces, with optional wrapping and end caps. [`skin`](https://github.com/BelfrySCAD/BOSL2/blob/master/skin.scad) joins a list of profiles and can insert points where their counts differ. Both are direct precedents for `net`. | [BSD-2-Clause](https://github.com/BelfrySCAD/BOSL2/blob/master/LICENSE) |
| KCL (Zoo) | [Functions](https://zoo.dev/docs/kcl-lang/functions) and [ranges](https://zoo.dev/docs/kcl-lang/arrays). [`patternTransform`](https://zoo.dev/docs/kcl-std/functions/std-solid-patternTransform) takes a function from copy number to transform. Its authors chose code as the stored model for [parameters, reuse and language models](https://zoo.dev/research/introducing-kcl). | [MIT](https://github.com/KittyCAD/modeling-app/blob/main/LICENSE) |
| CadQuery | Ordinary Python. [`parametricSurface`](https://cadquery.readthedocs.io/en/latest/classreference.html) samples a function of two numbers on an N by N grid and fits a surface. | [Apache-2.0](https://github.com/CadQuery/cadquery/blob/master/LICENSE) |
| build123d | [Ordinary Python](https://build123d.readthedocs.io/en/latest/) over a solid kernel. | [Apache-2.0](https://github.com/gumyr/build123d/blob/dev/LICENSE) |
| JSCAD | [JavaScript](https://github.com/jscad/OpenJSCAD.org). [`extrudeFromSlices`](https://github.com/jscad/OpenJSCAD.org/blob/master/packages/modeling/src/operations/extrusions/extrudeFromSlices.js) calls a function per slice and joins the walls. | [MIT](https://github.com/jscad/OpenJSCAD.org/blob/master/LICENSE) |
| ImplicitCAD | An OpenSCAD dialect in which a parameter can be a function, as in [`twist(h) = 35*cos(h*2*pi/60)`](https://github.com/Haskell-Things/ImplicitCAD#readme). | [AGPL-3.0](https://github.com/Haskell-Things/ImplicitCAD/blob/master/LICENSE) |
| libfive and Studio | Shapes are functions of position, scripted through [Scheme or Python bindings](https://github.com/libfive/libfive#readme). No language of its own. | [MPL-2.0 library, GPL Studio](https://libfive.com/) |
| Curv | A [pure functional language](https://github.com/curv3d/curv#readme) whose shapes are functions. The repository has moved to Codeberg. | [Apache-2.0](https://github.com/curv3d/curv/blob/master/LICENSE) |
| ShapeScript | `for` loops inside [paths](https://github.com/nicklockwood/ShapeScript/blob/main/docs/src/paths.md), plus [`loft`](https://github.com/nicklockwood/ShapeScript/blob/main/docs/src/builders.md) through differing sections. | [MIT](https://github.com/nicklockwood/ShapeScript#readme) |
| Sculta-Pipe | Near Matterwright's pipes, with [macros, comprehensions and arithmetic](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/docs/reference/language-and-formats.md). It reports caps of 512 items per range and 8,192 comprehension steps. | [GPL-3.0-or-later](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/Cargo.toml#L24) |

Most of these ended up with loops or a host language. Three also put the formula inside one operation: CadQuery, JSCAD and ImplicitCAD.

### Fields: one formula, many points

**Both major node systems let a formula drive every point in one step.** Blender describes a field as [a function whose result is calculated many times with different input data](https://docs.blender.org/manual/en/latest/modeling/geometry_nodes/fields.html) and uses Set Position as its example. Houdini's [Attribute Wrangle](https://www.sidefx.com/docs/houdini/nodes/sop/attribwrangle.html) runs a text snippet on every point. The snippet reads and writes [`@P`](https://www.sidefx.com/docs/houdini/vex/snippets.html). `deform` is that wrangle cut down to positions. Houdini's own page warns that wrangle code is very easy to get wrong.

### Small languages made for embedding

| Language | Deterministic and bounded | Floats | Size, as each project reports | License |
| --- | --- | --- | --- | --- |
| [Starlark](https://github.com/bazelbuild/starlark/blob/master/spec.md) in [Rust](https://github.com/meta/starlark-rust) | Specified as deterministic. No recursion or unbounded loops. | IEEE 754 double. The specification has no sine. | [695 KB crate](https://crates.io/api/v1/crates/starlark), [38 direct dependencies](https://github.com/facebook/starlark-rust/blob/main/starlark/Cargo.toml) (this project counted) | Apache-2.0 |
| [CEL](https://github.com/google/cel-spec/blob/master/doc/langdef.md) in [Rust](https://github.com/cel-rust/cel-rust) | Terminating and free of side effects | 64-bit IEEE. The definition lists no sine. | [252 KB crate](https://crates.io/api/v1/crates/cel) | [Apache-2.0](https://github.com/google/cel-spec/blob/master/LICENSE) specification, MIT crate |
| [Jsonnet](https://jsonnet.org/ref/spec.html) | Pure values. This review found no bound on evaluation in the specification. | IEEE double. [Has `std.sin`](https://jsonnet.org/ref/stdlib.html) without a stated precision. | Not found | [Apache-2.0](https://github.com/google/jsonnet/blob/master/LICENSE) |
| [Dhall](https://github.com/dhall-lang/dhall-lang#readme) | Always terminates | [The standard](https://github.com/dhall-lang/dhall-lang/blob/master/standard/beta-normalization.md) gives `Double` only conversion to text, so it cannot compute coordinates. | Not found | [BSD-3-Clause](https://github.com/dhall-lang/dhall-lang/blob/master/LICENSE) |
| [CUE](https://cuelang.org/docs/reference/spec/) | Not established by the pages read | Decimal floats, yet [`math.Sin`](https://pkg.go.dev/cuelang.org/go/pkg/math) takes `float64`. Written in Go. | Not found | [Apache-2.0](https://github.com/cue-lang/cue/blob/master/LICENSE) |
| [Rhai](https://github.com/rhaiscript/rhai) | [Unbounded by default](https://rhai.rs/book/safety/max-operations.html). The host can cap operations. | `f64` with [`sin` and `cos`](https://rhai.rs/book/language/num-fn.html). `libm` is wired only to the [`no_std` build](https://github.com/rhaiscript/rhai/blob/main/Cargo.toml). | [525 KB crate](https://crates.io/api/v1/crates/rhai), 8 required dependencies (this project counted) | MIT or Apache-2.0 |
| [Lua 5.4](https://www.lua.org/manual/5.4/manual.html) | Unbounded unless the host sets a count hook. Table traversal order is unspecified. | Usually IEEE double | [Library 484 KB](https://www.lua.org/about.html) on 64-bit Linux, for 5.5.1 | [MIT](https://www.lua.org/license.html) |

**None of them specifies the last bit of a sine.** Adopting one would not remove the identity problem. The host would still have to supply its own functions.

### What studies of language models measured

- **Format matters, and fewer features did not help.** [P3D-Bench](https://arxiv.org/html/2606.11152v2) ran eleven general models on 400 text, 400 image and 203 assembly cases. On text descriptions, judges scored all nine models tested higher in OpenSCAD than in a minimal JSON format. On images, valid programs ranged from 0.98 to 1.00 for OpenSCAD and from 0.34 to 0.94 for CadQuery. The authors trace most CadQuery failures to wrong arguments. The formats differ in their operations as well as their grammar, so this does not isolate loops.
- **Terser was not better.** This project's [analysis of Sculta's logs](research.md#can-agents-use-an-unfamiliar-language) covers 48 matched tasks. The terser dialect used fewer median code tokens (89 against 117) and passed fewer first attempts (35 against 39).
- **Python does not guarantee a script that runs.** In [BlenderLLM](https://arxiv.org/html/2412.14203)'s tests with one example, closed general models had syntax error rates of 15.6% to 30.2% in their Blender Python on simulated requests. [Query2CAD](https://arxiv.org/html/2406.00144) tested FreeCAD macros on 57 requests. GPT-4 Turbo passed 53.6% at once and 76.7% after feedback, and 69% of its 13 remaining failures were code that did not run. [CADCodeVerify](https://arxiv.org/html/2410.05340) chose CadQuery over OpenSCAD because it is Python, without testing that choice. With its visual feedback, GPT-4's code compiled for 96.5% of 200 prompts. These models are older than the ones in our trials.
- **Joining sections has been given to a model before.** [MeshCoder](https://arxiv.org/html/2508.14879) trained a model to write Blender Python with a small set of functions. One of them, Bridge Loop, joins matching vertices of 2D sections, as `net` would. The model was trained on that set, so this does not show what an untrained one would choose.
- **A short grammar teaches an unseen language partway.** On [CangjieBench](https://arxiv.org/html/2603.14501v1), 248 tasks in a general-purpose language, GPT-5 passed 4.3% with no help and 53.8% with a 2,146-token grammar. An agent that could consult the documentation passed 77.6%.
- **Without documentation an unfamiliar language can fail completely.** Frontier models passed [0% of instruction and tutorial tasks in FORM](https://arxiv.org/abs/2609.23367) in one attempt with no documentation.
- **Grammar in the prompt helps with domain languages.** [Grammar prompting](https://arxiv.org/abs/2305.19234) reported competitive results on parsing, planning and molecule tasks. None is geometry.
- **Coordinates are expensive as text.** [LLaMA-Mesh](https://arxiv.org/html/2411.09595v1) notes that decimal vertices give long token sequences. It rounds them to 64 steps per axis and trains on meshes of at most 500 faces.

This review found no study that changes only the presence of arithmetic, loops or a formula operation in a modelling language. The experiment above would be a first measurement.

## Details

**Three subjects.** A *bracket*: an 80 by 60 by 6 mm plate with four bolt holes and a bore. A *petal*: one curved, rippled sheet on a 17 by 17 cage. A *fin ladder*, invented for this note: twelve fins climb a post, each turned 25 degrees and shorter than the last.

Proxy tokens follow [0017](adr/0017-command-language.md). These scripts were written for this note and have not been run, and all counts are this project's estimates. The petal formula is far simpler than any delivered petal.

| Form | Bracket | Petal | Fin ladder |
| --- | ---: | ---: | ---: |
| Commands as they are | 104 | 6,767 | 437 |
| With `net` and typed points | 104 | 4,207 | not applicable |
| With `deform` | 104 | 126 | 111, similar shape |
| With a scaling `repeat` | 104 | 6,767 | 89, similar shape |
| With arrays by reference | 104 | 49, plus 224 for a program beside it | 437 |
| With constants and arithmetic | 136 | 6,767 | 622 |
| With Starlark or similar embedded | 129 | 228 | 128 |
| With our own comprehensions | 94 | 211 | 99 |
| Python | 140 | 243 | 139 |

```text
units mm
plate=box size=[80,60,6]
bolts=cylinder bottom_radius=3.3 top_radius=3.3 height=10 | translate offset=[-30,-20,0] | repeat count=2 offset=[60,0,0] | repeat count=2 offset=[0,40,0]
bore=cylinder bottom_radius=10 top_radius=10 height=10 segments=64
bracket=difference plate bolts bore
part bracket=bracket
```

The bracket is already short because `repeat` states the hole pattern. The petal needs 289 points and 256 faces. The ladder needs a line per fin. An agent without a shell could not have computed the petal's points at all.

### `net`

```text
shard=net points=[[...],...] columns=6 closed=true caps="point"
```

- **As built.** `net@1` takes `start` and `end` in place of `caps`, and adds `rows` and `faces` so that further points and listed faces stay in the statement. The [geometry README](../crates/mw-geom/README.md) has the exact form. It does not report collapsed faces, which `describe` finds afterwards. Its reference line states which way the faces point, and the command guide grew by 338 characters and the Python guide by 332 (this project counted), against the 200 estimated below.
- **Writing it.** Rows of points and a column count go in and faces come out. Rows can close into rings. Ends can stay open, take a flat cap or close on a centre point, as the delivered sources do. Forks and patches still need `mesh` and `weld`.
- **Identities.** The same as `mesh`: points are stored and hashed by their bits. No new maths.
- **Errors.** Report a point count that the columns do not divide, and the row of any collapsed face.
- **Cost (estimate).** 100 to 150 lines in one crate and about 200 characters of reference in each guide. No new dependency or value kind.

### `deform`

```text
petal=grid width=2 depth=1 x_divisions=16 y_divisions=16 | deform formula="v=y+0.5; s=x; x=s*(2.5+26*sin(2.3*v)^1.2); y=48*v-6*s^2*v^4; z=9*v^3+7*s^2*v+1.2*v^3*sin(11*s+2)" | subdivide levels=2 boundary="all"
```

- **Writing it.** A list of assignments runs once per vertex, reads the position and writes a new one. Twist, taper and bend need no operation of their own. Work is bounded by formula length times vertex count.
- **It fits an open sheet best.** Four limits show on other shapes.
  - *No normals.* A mesh stores positions, faces, groups and creases. A vertex on a box corner or an unwelded seam has no single normal, and two copies of a seam point could move apart. Leave normals out of the first version.
  - *No grid coordinates.* Position stands for them only on a flat `grid`. After the first bend they are gone. `repeat` gives no copy index either, so "every third fin" needs a trick with position.
  - *No sums or maxima.* Scaling to a measured height needs a second pass, as both delivered petals do.
  - *Faces can flip or collapse.* `x=-x` turns a solid inside out. Moving vertices today checks only that the numbers are finite. Booleans then refuse inward or degenerate faces and GLB export refuses collapsed ones, far from the cause. `deform` should report zero-area faces and a changed sign of volume itself.
- **Identities.** As above, it needs pinned maths. Reformatting the formula also changes its ID and every ID built on it.
- **Reach.** Text parameters stop at 256 bytes. A formula of its own needs an eighth value kind, which touches the [core](../crates/mw-core/src/value.rs) and its [hash tags](adr/0003-recipe-identities.md), the script parser, the Python argument checks and both guides. A trial version could use a text parameter and stay in the registry. It would report syntax errors only at `run`. The formula above is 96 bytes.
- **Errors.** Give the position inside the formula and, for a non-finite result, the vertex. This must not widen the gap in [issue 31](https://github.com/millZach/Matterwright/issues/31).
- **Cost (estimate).** 450 to 600 lines with the new kind, or 300 to 400 as text, plus about 360 characters of reference and `libm`, which the lock file already holds.
- **Write the evaluator or reuse one.** [exmex](https://github.com/bertiqwerty/exmex) is the closest fit: [MIT](https://github.com/bertiqwerty/exmex/blob/main/LICENSE-MIT) or Apache-2.0, active this month, and the host supplies [its own operator table](https://github.com/bertiqwerty/exmex/blob/main/src/operators.rs), `sin` included. It would add `regex` and `smallvec` and about 7,400 lines (this project counted) to replace perhaps 200 to 300 of ours (estimate). Assignments, name checks and error positions would still be ours. [fasteval](https://github.com/likebike/fasteval) is [MIT](https://github.com/likebike/fasteval/blob/master/LICENSE) without dependencies, but [built-in names win over the host's](https://github.com/likebike/fasteval/blob/master/src/parser.rs) and its `sin` is [Rust's own](https://github.com/likebike/fasteval/blob/master/src/evaler.rs). Current [evalexpr](https://github.com/ISibboI/evalexpr/blob/main/Cargo.toml) is AGPL-3.0 and ruled out. Writing a small one looks better, with exmex as a cross-check in tests.
- **[Fidget](https://github.com/mkeeter/fidget) could not serve it as it stands.** The plan names it for blended organic forms in stage 3. It is [MPL-2.0](https://github.com/mkeeter/fidget/blob/main/LICENSE.txt), which this project's license check allows and which keeps changes to its own files under MPL. It [evaluates in 32-bit floats](https://github.com/mkeeter/fidget#readme), where meshes use 64, and its [operations](https://github.com/mkeeter/fidget/blob/main/fidget-core/src/context/op.rs) have no general power and call Rust's own `sin`. Its core crate is [90 KB as published](https://crates.io/api/v1/crates/fidget-core) with seven dependencies of its own (this project counted). The effect on our binary is not measured. Stage 3 will still need a way to write a field, so choose one formula syntax for both.

### `repeat` with a scale per step

A `scale` parameter would shrink each copy by a constant factor and keep fins rigid, where `deform` tapers them. It is perhaps 20 lines (estimate). It needs a new version of `repeat`, which changes the ID of every node that uses it. Wait for a source that asks for it.

### Python only

**What goes and what must change** (this project counted)

| Piece | With Python only |
| --- | --- |
| [Language crate](../crates/mw-lang/README.md) | All 686 lines go, with 486 of tests and 33 of fixtures. `print` goes too, since nothing could read its output. |
| Wire protocol | `run` loses its `script` field, and `show` and `import` must return the recipe as JSON. Clients that read `script` break. |
| Rust tests | 41 of 62 tests in the engine and command-line crates feed scripts, on about 114 lines. |
| Python tests and guide | Four tests send or read scripts. The guide is cut from the engine's command reference and its worked example is a script. |
| Benchmark and review driver | Both build scripts as text. The driver holds four and edits three example files by replacing text. |
| Trial kit | Its command arm, the observer and their tests can retire with the comparison. |
| Examples | Three scripts (24 lines) go. Three Python files and four recipes stay. |
| Stored revisions | No change. They hold a normalized recipe and never held a script. |

- **Cost (estimate).** About 1,200 lines go and 800 to 1,500 change, mostly tests. The gain is one guide and one interface to teach. It adds no capability.
- **What is lost.** The short form on dimensioned work. A source that can only describe a graph: the script parser opens no files and evaluates nothing, so reading one from a stranger is safe, while Python runs with the reader's rights. A host without Python, which would have only recipe JSON. `mw` stays either way, for review and for the helper.
- **Memory.** [Measured by this project](../crates/mw-py/README.md#measurements), the Python host adds 10.6 MiB on a box and 10.8 MiB on a 2-million-quad grid. The locator medians differ by 14.5 MiB. That triples a small run and hardly matters for a large mesh. The larger risk is a long script that keeps everything in one process, as in the 544.7 MiB sitting.

**Three safeguards would remove most of the loss.**

1. *Pinned maths from the engine.* Offer `mw.sin` and the rest from `libm`, about 100 lines (estimate). An agent can still call `math.sin`, so the guide must say why not to.
2. *The helper by default.* Geometry then runs in short-lived `mw` processes. On the large grid this project measured 16.0 MiB in the host and no added time (1,346 against 1,348 ms). Each small call would pay for a process start. A whole `mw run` on a box takes 20 ms.
3. *The recipe beside the source.* A delivery then replays without running its code. Large arrays are stored by reference today, so they must be written out, at 100 to 200 lines (estimate). JSON costs about 3.5 times the proxy tokens of a script (521 against 151 for [the twelve-call assembly](adr/0017-command-language.md), measured by this project), which matters little if no model reads it.

The trial kit already runs delivered Python only in a sandbox, and does the same for scripts. Keep that in any case.

### A command language that computes

**Arrays by reference.** `mesh vertices={"file":"petal.points.json"}` would shorten scripts to the work that computes them.

- A run already stores arrays of 4,096 bytes or more and accepts them by ID in the same project. Missing are a way to store one without a script, a form that works in a new project, a digest of the file and errors that name it. About 150 lines (estimate).
- The parser reads no files today, which is what makes a script safe to open. The engine would have to resolve the name beside the script and refuse absolute paths, `..` and links that lead out.
- It leaves the calculation outside the model, the weakness the petal revision exposed.

**Constants and arithmetic.** `let w=80` and `offset=[inset-w/2,0,0]` let one edit move the holes with the plate.

- Values resolve before hashing. The four basic operations and `sqrt` are safe. Leave sine out or pin it. `show` would lose the names.
- About 300 lines and 200 characters of reference (estimate). The locator revision changed one diameter, typed as two radii. A larger assembly might ask for more.

**An embedded language.** Starlark fits best: deterministic, bounded and close to Python.

- The host must supply its own `sin`. It is the largest dependency here, and its effect on binary size and memory is not measured.
- Nothing separates it from Python except a host without Python, which no trial covers.

**Loops of our own.**

```text
fins=[box size=[10-0.5*i,1,3] | translate offset=[6-0.25*i,0,2.2*i] | rotate angle=25*i for i in 0..=11]
ladder=join post *fins
```

- Shortest for repeated parts. The sketch needs an inclusive range and a way to spread a list over inputs, two more things to specify.
- Values resolve to literals, so sines need pinned maths. Each copy gets a generated label, as pipes and Python calls do today. Labels enter the revision ID only, so nodes and measurements stay reusable.
- An error must carry the loop values. 800 lines or more and 600 to 1,000 characters of reference (estimate).
- Organic Python sources use 21 to 37 loops or comprehensions each and the invented ones 36 (this project counted). That argues as well for Python as for a second looping language.

**Stages 2 to 5 would ask for more.** This is a reading of [the plan](plan.md#stages), not a measurement. Materials, lights and cameras in stage 2 are named records, which a flat language states well. After that the point problem returns: skin weights per vertex, keyframes over time, guide curves for hair. Each is an array that someone must compute, and probably a new value kind in both hosts. Python gains them by looping. A command language would need more operations like `net` and `deform`, files, or loops.

## Open questions

- Do `sphere`, `rotate` and `revolve` give identical mesh bytes on Windows and Linux today?
- Does the short form's advantage hold on a larger assembly?
- Should a saved revision also keep the authored source? Comments, constants and Python code are all lost today.

**Sources that could not be opened.** The CORE-MATH source repository refused automated access, so the claims above rest on its project page. Its slides on differences between maths libraries did not load, and are not cited. KCL's cheat sheet for Python users was not found at the address tried.

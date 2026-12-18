# Stage 1 development assignments

These nine assignments test whether an agent can deliver a named mesh assembly or surface, then revise it without disturbing accepted geometry. Each group has three independent subjects.

| Group | What varies | Assignments in `dev/` |
| --- | --- | --- |
| Measured | Dimensions, fits, layout and fidelity to a supplied mesh | `measured-locator`, `measured-choir-steps`, `measured-code-stamp` |
| Organic | Local changes to a smooth animal, anatomical form or open surface | `organic-manatee`, `organic-molar`, `organic-poppy` |
| Invented | Relationships specified in words, with the design left to the agent | `invented-hushmark`, `invented-thunder-comb`, `invented-undercity` |

These are development tasks. Reserve at least two additional independently written tasks per group unseen until the interface is frozen. Keep a view independent of modeling feedback where practical.

## Running a trial

Use the [trial runner](trials/README.md) from the repository root. Prepare both release hosts once in a private folder outside any repository, then run a pair and print its report.

```text
python -m eval.trials prepare --out <folder>
python -m eval.trials run --out <folder> --task eval/dev/measured-choir-steps --sitter astra --language pair --condition measurements --seed 1 --seconds 600
python -m eval.trials summary --out <folder>
```

The defaults are one repeat, a seeded language pair and 600 seconds per phase. Each phase starts a fresh sitting of GPT-6.3-Astra via Codex at xhigh effort, Gemini 4 Neon via agy at xhigh effort or Claude Opus 5.5 via agy at high effort, the top setting agy offers for it. The feedback condition allows unlimited measurements and either zero review sheets or up to two per phase. A view requested by the assignment is a separate delivered file, `requested.png`. The runner grades each delivery and its clean rebuild. Without a first GLB it records the revision as a failure and skips that sitting. Invalid trials appear separately in the summary.

The lead still checks guide and example coverage, reviews the event logs and confirms image receipt, framing, camera consistency and requested views where evidence permits. The runner cannot establish every file read or image view. It leaves rubric review, comparison with user ratings, the notes and workaround analysis, and inspection without semantic labels to a separate review. It does not compare with headless Blender, separate helper startup from edit time, measure whole-machine RAM, convert usage to money or recover unreported tokens. The summary shows results with the strongest task removed where possible. The lead judges whether the conclusion changes.

1. Give the sitter an isolated copy of `brief.md` and any input it names (`blank.obj` for the stamp). **Never show the sitter `checks.json`, `rubric.md`, `notes.md`, this evaluator guide or the target verification code.** Keep the repository and grading output outside its workspace. Supply the same file and coordinate conventions to both languages.
2. Compare the Python library and compact command language on the same tasks with equivalent operations, the same model and settings, the same examples, feedback, budgets and grader. Match documentation coverage across the two languages. Repeat trials with fresh contexts and paired settings. Keep the number of trials and stopping rule fixed across languages.
3. Provide routine measurements. In trials with images, deliver one compact neutral review sheet at blockout and before acceptance. Include the whole object and a complementary view, section or detail. Confirm the sitter received the image. Keep comparison cameras fixed across edits. Add a requested view separately. In measurements-only trials the sitter can deliver that view but cannot open it.
4. Save the source, inputs, settings, first GLB and views. Reopen the GLB and grade the evaluated geometry. Then give the sitter `revision.md` and keep the first delivery immutable. For a view-only request, an unchanged GLB can serve as both deliveries. Save the second copy as `revised.glb`. Reopen and grade the revised GLB, including protected areas. Check a clean rebuild within the same tolerances. Record missing evidence and preserve failures in the results.
5. Have a fresh reviewer answer the four to six yes-or-no questions in `rubric.md` using only the brief and **one** review image, which can be a sheet. Give the reviewer no method, prior scores or evaluator notes. The questions assess visible intent, coherence and readability. Keep ratings advisory and record unresolved judgments when images are unavailable. Compare with user ratings before drawing conclusions from visual scores.
6. Use `notes.md` to distinguish transferable solutions from task-specific workarounds. Record the latter separately. Repeat inspection without semantic labels as a diagnostic. Retain the part mapping only on the grader side, and report which diagnoses lost precision.

Report first delivery and revision separately by task, group and language, including spread over repeats. Record expected and measured values, accuracy, failures, retries, time, system RAM, cost per verified revision and **all text and image tokens, including documentation and retries**. Separate helper startup from routine edit time. Compare against headless Blender at equivalent accuracy. Check whether removing the strongest task changes the conclusion.

## Grading files

Run `python eval/tools/verify_targets.py` from the repository root. It checks recorded arithmetic, stated tolerances, verbatim source sentences and the stamp's input digest. It also checks the stamp's pads and clipped edge, the choir's treads, the molar's two sides, the manatee's paddle sections, the city's tower lines and both plane seats. A reviewer still checks every other region and whether each sentence supports the measurement, its thresholds and its interpretation in context.

### Grading a delivery

Use Python 3.11 or later. From the repository root, run

```text
python -m pip install -r eval/tools/requirements.txt
python eval/tools/grade.py <checks.json> --initial <first.glb> [--revision <revised.glb>] [--out <result.json>]
```

The grader reopens each delivery and writes JSON to stdout or atomically replaces `--out`, which must not name an input.
Omit `--revision` to grade just the initial delivery. A phase is `accepted` if every required check passes.

- `pass` means the entire measurement interval lies inside the inclusive limits.
- `fail` means it lies outside, or exactly one clipped surface in a surface comparison is empty.
- `no_evidence` means missing or ambiguous input, undefined geometry or unresolved uncertainty.

When a value equals a limit, the grader decides the result if it can make the comparison exactly from the stored coordinates. Otherwise it may report `no_evidence`.
When a comparison spans two deliveries, the reason for a missing part, an ambiguous part or a part without triangles identifies the first or revised delivery.

Exit code 0 means a report was produced, even for unreadable or rejected deliveries.
An unreadable first file only blocks revision checks using `against: initial` or `ratio`.
Usage errors and missing or malformed checks give exit code 2 and a diagnostic on stderr.
Use self-contained GLBs. Required extensions other than mesh quantization are unsupported.
The reader normalizes node quaternions with lengths in [0.995, 1.005]. Other lengths give `no_evidence`.
The reader limits each accessor to 10 million entries. Each surface comparison has a
[work budget](#surface-comparison-cost) shared by all its parts.
The grader ignores points, lines, skins, morph targets and animations. It measures stored
triangle surfaces under scene transforms. Visual intent and view delivery require separate review.

Each `checks.json` has three entries.

| Entry | Meaning |
| --- | --- |
| `initial` | Array of checks with unique names for the first GLB. |
| `revision` | `request` repeats the follow-up. Start with all initial checks, substitute each `replace` record by matching `name`, then add all `preserve` records. An empty replacement list keeps every check. |
| `intentional` | Authored features to preserve and exclude from defect reports. These exceptions apply only to the stated parts and relationships. |

Targets describe the requested designs. Tolerances are grading allowances for polygon approximation and export precision unless the brief specifies them. No value here reports engine performance.

Every check has a unique `name` within its phase, a measurement `kind`, an ordered `parts` array of case-sensitive names, `units`, a Boolean `required`, and `source`, a verbatim sentence from the brief. Read the sentence in the context of the full specifications and any supplied input. The follow-up selects the requested change. Each check has either `target` and an absolute `tolerance` or inclusive `min` and `max` bounds. Compare unrounded results. Counts are exact. Required checks must all pass. Advisory results have no effect on acceptance.

### Geometry conventions

Use the union of the part names in the initial, replacement and preservation checks in both files, even when grading only the first file. Resolve all requested part roots in the default scene before assigning triangles. For each name use the unique matching node. If several nodes share a requested name, report that name as ambiguous and skip those nodes as roots for it. Their triangles go to the next part root toward the scene root. If no node matches, use every node that instances the uniquely named mesh as a root for that part. Several meshes sharing the name make it ambiguous in the same way, and none of their nodes is a root for it. Two names claiming the same root are ambiguous.

Starting at each mesh node and walking toward the scene root, assign its triangles only to the first part root encountered. Apply world transforms, count each triangle instance once and keep distinct named parts separate even where faces coincide. Before any measurement, discard and note triangles with exactly zero area in world space. Report missing evidence for a part with no triangles left.

Work in right-handed coordinates with **+Z up, front toward -Y** and +X to the viewer's right from the front. Convert standard glTF world coordinates in meters from `(x, y, z)` to `(x, -z, y)` and multiply by 1,000 for millimeters or 100 for centimeters. The supplied OBJ is already in the brief's frame and units. Never fit, rescale or realign one delivery to another.

In every assignment, accept an inclusive `min`/`max` length range from `min − ε` through `max + ε`, where `ε = min(4 × 2⁻²⁴ × M, 10⁻⁵ × D)`. `M` is the largest absolute value, in the check's units, among the listed parts' world coordinates, their stored vertex positions and the translations of their nodes and ancestors, because positions round before a node transform is applied. `D` is the diagonal of the box that bounds the listed parts in world coordinates. For a length range with `against: initial`, compute `M` and `D` from the revised delivery alone, before clipping.

Float32 rounding can move each coordinate by up to about `2⁻²⁴ × M`. For two endpoints in three dimensions the error factor is at most `2√3`, rounded up to four here. The cap keeps a model stored far from the origin, or behind large canceling offsets, from widening its own limits. Parts that span 100 mm never gain more than 0.001 mm. A file whose rounding exceeds the cap is graded on what it stores. Keep counts exact and use stated target tolerances as written.

Distances, coordinates, plane offsets and radii use the brief's `mm` or `cm`. Volumes use `mm3` or `cm3`. For `count` and dimensionless `ratio` checks, read geometric inputs in the length unit of the first dimensional check, scanning initial, replacement and preservation checks in that order. Use millimeters if there is none.

An optional `region` is an intersection of closed axis intervals, for example `{"x":[null,0],"z":[null,-6]}`. A null endpoint is unbounded. Omitted axes are unrestricted. Clip triangles to the region, including points on cut edges, without adding caps. Omission selects the whole surface.

Use exact geometric definitions below. A numerical implementation may bound error adaptively. Refine uncertain results near a threshold. Missing or ambiguous parts, non-finite positions, undefined measurements or unresolved numerical uncertainty cannot earn a pass. Report missing evidence separately from a measured violation. No unrequested symmetry, contact, closure or physical plausibility test may disqualify a design.

### Measurement vocabulary

Only the following kinds are used. Fields in the middle column supplement the common check fields.

| Kind | Fields | Measurement |
| --- | --- | --- |
| `extent` | `axis`, `stat`, optional `region` and `against` | Minimum coordinate (`min`), maximum (`max`) or their difference (`span`) across selected surfaces along `x`, `y` or `z`. With `against: initial`, report the absolute difference between that statistic in the revision and the first GLB, using the same parts and region in both. An empty selection is undefined. |
| `extent` with `compare` | `axis`, `stat`, optional `region`, `compare` | Count nonempty selections whose extent satisfies the comparison in this delivery. |
| `extent` with `section` | `axis`, `stat`, optional `region`, `section` | Greatest span at a single station (`span`), or least absolute midpoint offset among stations attaining that span (`center_error`), in mm or cm. |
| `shells` | None | Number of edge-connected triangle components within the named part. |
| `handles` | One part | Sum of `1 − (V − E + F) / 2` over the part's shells, in `count`. |
| `boundaries` | None | Number of simple loops of free edges across that part's shells. Zero means closed. |
| `volume` | None | Sum of enclosed volumes of the part's separate solid shells. Use the absolute signed tetrahedral sum per consistently oriented closed shell. |
| `clearance` | Optional `stat` | For each solid shell of the second part, measure its minimum Euclidean distance to the first solid, including face interiors and edges. Contact, overlap or containment gives zero. Report the smallest gap (`min`, default) or the largest (`max`) to test seating of every shell. |
| `contacts` | None | Number of unordered pairs of distinct solid shells with zero clearance, including pairs within one listed part. |
| `contacts` on a plane | `plane`, `at`, `coverage` together | Number of solid shells of the second part seated on the first at the specified coordinate, in `count`. |
| `contours` | `plane`, `at`, `select`, optional `region` | Count section loops of the selected type whose entire boundary lies in the region. |
| `radial_error` | `plane`, `select`, `radius` | Worst absolute difference between the prescribed radius and distance to the coordinate axis normal to the section, over the full axial span defined below. |
| `occupied` | `plane`, `at` | Count holes in the first part's section that each wholly contain exactly one outer contour of the second part. The entire contour must lie strictly inside the hole's loop and strictly outside every island of the first part within it. |
| `surface_error` | `against`, optional `region`, plus `plane` and `at` for reflection | Symmetric surface distance as defined below. |
| `surface_error` against an input | `against: "input"`, `obj`, `sha256`, optional `region` | Symmetric surface distance from one named part to the entire supplied OBJ, in mm or cm. Use `min: 0` and `max: 0`. |

For `extent` with `section`, set `section.select` to `widest` and `section.plane` to a coordinate axis different from `axis`. Omit `compare` and `against`. Clip the named surfaces first. At each coordinate along the plane axis, take the minimum and maximum along the measurement axis at that same station. A point has span zero. Ignore empty stations. An entirely empty selection is undefined. Open surfaces and stations on the clipping boundary count. The row's `station` names a station that attains the result, for either statistic, as an exact rational string in the check's units. When several do, it is the one with the lowest coordinate.

For `center_error` only, supply a numeric `section.center` in the check's units. Compare it with the midpoint of the two extrema at a widest station. Any tied widest station may give the best center, including one between vertices on a plateau. Ties are exact. Rounding in a delivered file usually leaves a single widest station, so a plateau whose midpoint drifts is judged at whichever station the stored numbers make widest. The grader merges exact piecewise linear envelopes of projected edges and checks their crossings, isolated stations and constant-width intervals.

For `extent` with `compare`, use `count` and omit `against`. The first part supplies the left statistic in the stated region. Set `compare.op` to `lt`, `gt` or `ge` for <, > or ≥. Compare stored values exactly, without a margin.

- With one part, supply either a finite `compare.value` in the assignment's length unit or a `compare.stat` on the same axis. With two distinct parts, use `compare.stat` on the second part. Only a statistic can take a `compare.region`. Omitting it selects the whole right surface.
- The result is zero or one unless `compare.each` is `shell`. In that case, split the first part into edge-connected shells before clipping and count those satisfying the comparison against the same right operand. Open surfaces are allowed.
- An empty left selection contributes zero. An empty right selection is undefined even if the left is empty. The report gives both `operands` as exact rational strings, with the left values sorted and `null` for empty selections.

For topology, join coincident positions within each part across primitive and normal seams. Treat an edge split at an intervening vertex as the same chain on both sides. Do not join nearby distinct surfaces. A free edge belongs to exactly one triangle. The boundary count is undefined only if an edge belongs to more than two triangles or more than two free edges meet at a vertex.

Two closed shells that meet only at a point remain separate, keep their volumes, count as one contact and have zero boundaries. This holds even when the point lies on an edge, whether or not the edge is split there.

For `handles`, every shell must be closed and orientable with exactly two triangles per edge. Otherwise the result is missing evidence. Count one vertex V per connected fan at a position, each split edge E once and each triangle F once. A point of self-contact leaves the count unchanged. This measures the stored surface without testing crossings or passage direction. A ring has one handle, a sphere has none and a blind pocket adds none.

Only a `handles` range may use `"max": null` to require at least the integer `min` with no upper limit.

A `handles` check, an `extent` check with `compare`, a `contours` check with a `region` and a `contacts` check on a plane need whole-number limits and zero tolerance. A check file that gives them anything else is malformed.

For solid measurements, infer consistent winding within each shell. Report missing evidence if no consistent orientation exists.

Measure `volume`, `contours`, `occupied`, `clearance` and `contacts` on the stored shells without first testing for self-crossings. A crossing makes a measurement undefined only if it prevents that measurement, for example when crossing contours have no clear nesting depth in the requested section.

For `contacts` on a plane, give exactly two distinct parts in order. The first lies on the negative side of the plane and the second on the positive side. Set `plane` to `x`, `y` or `z` and `at` to the coordinate in the inherited length unit. Compute the export allowance ε above on both complete parts. Let a be the first part's maximum along that axis and b the minimum of one shell of the second. Count that shell only if |a − at|, |b − at| and |b − a| are each at most ε. The first two bounds limit displacement from the plane. The third independently limits penetration and stand-off.

Use outward faces pointing toward the positive side on the first part and toward the negative side on the shell. Ignore edge-on faces. A triangle is **in the band** if each of its three corners is within ε of the relevant extremum (a on the first part, b on the shell). It is **flat over the part** if its plane stays within ε of that extremum at all four corners of the projected bounding rectangle of the entire first part or the individual second shell. This stronger test can amplify rounding on a small triangle.

Intersect opposing triangles in projection. Keep an overlap only if both triangles are in the band, the overlap has positive area and the absolute height difference is at most ε at every overlap vertex, hence throughout the overlap. A point or edge alone never counts. A shell with no kept overlap contributes zero in either mode.

- `coverage: "footprint"` requires full coverage. The footprint is the orthogonal projection of all the shell's negative-facing triangles, including those outside the band, so a fold of zero thickness does not count. The entire footprint must lie in the union of kept overlaps expanded by ±ε along both planar axes. This allows rounding at an edge without extending any triangle's plane. It also covers any part of the footprint within ε of a kept overlap, so a blade no wider than 2ε whose finely divided edge touches along its length counts as seated in both modes. A small foot under a wider pad leaves part of the footprint unsupported. This check does not establish the pad's intended outline or dimensions.
- `coverage: "patch"` needs a kept overlap between two faces that are flat over their parts, or full coverage under the footprint rule. A flat patch of any positive area suffices. If there are kept overlaps but none between two such faces and coverage is incomplete, the row gives `no_evidence`. A finely divided tip can have contact within the allowance without establishing a seat. In the city, the check proves the two bases share a face of some size and says nothing about the rest of the foundation.

Neither mode imposes symmetry or a minimum contact percentage. Invalid solids, unresolved orientation or an undecided coverage test give `no_evidence` with a reason. For an irrational expansion the grader proves coverage with a lower bound or a miss with an upper bound. The grader also reports missing evidence if it exhausts its limits of 1,000,000 polygon tests per check or 4,096 pending fragments per subtraction sequence.

For sections, `plane` names the constant axis and `at` gives its coordinate for a single section. Fill each shell's section separately and take their union, even for nested shells. Volume still adds each shell's absolute volume separately. Take the planar boundary of the union, ignoring isolated tangencies and internal triangulation. Count closed contours once. From the unbounded exterior, even nesting depth selects `outer` outlines and odd depth selects `inner` holes.

For `contours` with a `region`, classify the full union section first. Then keep only complete loops inside the closed intervals, including the plane coordinate. A tangent loop can count. A loop straddling a divider counts on neither side. No qualifying loops gives zero. An undefined section remains undefined.

For `radial_error`, take the supremum over every section strictly between the part's measured minimum and maximum along `plane`. Include all points on the selected contours, including chord interiors and one-sided limits at both ends. An empty selection at any interior section makes the measurement undefined. A finite set of sampled sections alone cannot establish a pass.

For `surface_error`, take the maximum of the two directed Hausdorff distances. Each direction uses the supremum over the entire source surface of the nearest distance to the other triangle surface. Vertex order, density and face indices need not match. Two empty clips have zero distance. If only one is empty the comparison fails.

- With `against: initial`, compare each listed part to the same name in the first GLB. Apply the same region to both surfaces and take the largest per-part error.
- With `against: input`, clip the part and the supplied surface to the same region. Only the export allowance applies, using the delivered part alone before clipping. This check is independent of the first delivery. An unreadable, changed, malformed or empty reference gives `no_evidence` only for its dependent rows.
- With `against: mirror`, reflect the first listed part across the specified plane, then clip both surfaces to the region and compare them in the same delivery. Reflection maps the chosen coordinate to twice `at` minus that coordinate.
- For `ratio`, divide the distance by the diagonal of the axis-aligned bounding box of all listed initial parts together before clipping. A zero diagonal is undefined.

Set `obj` to one sibling file name ending in `.obj` in the checks directory. On every platform the name must also be usable on Windows: no `\ / : * ? " < > |` or control characters, no device name such as `CON.obj`, and at least one character before `.obj`. Paths, drives, streams, folders, links that leave the directory or form a circle and aliases of `--out` are invalid. An invalid name is an error in the check file and nothing is graded. These rules cover every record of both phases, also when only the first delivery is given. Set `sha256` to the 64 lowercase hexadecimal digits of the file's SHA-256 after replacing CRLF with LF and changing nothing else. The row's `input` records the file name (`obj`), raw byte count (`bytes`), raw `sha256`, `normalized_sha256` and any discarded triangles in `notes`.

The grader reads UTF-8 OBJ with lines ended by LF or CRLF, fields separated by spaces or tabs, blank lines, `#` comments, ignored `o` labels, `v` followed by three finite decimal coordinates and `f` followed by three positive one-based indices into preceding vertices. Other records, external references and a carriage return elsewhere are unsupported. Coordinates are exact in the check's frame and units. At least one triangle must have nonzero area before clipping.

A numerical pass establishes only the measured requirements. In particular, a view-only edit is checked for unchanged geometry here. Delivery of the new view is separate review evidence.

### Surface comparison cost

The grader first tries to bound whole triangles using nearby vertices of the other surface. It includes the distance from the interior to a corner, so matching vertices alone cannot hide a hole. It searches for exact nearest points and subdivides only where the bounds still leave the verdict open.

This project sets the following limits per `surface_error` check, shared across parts and both directions.

| Budget | Limit | What counts |
| --- | ---: | --- |
| Triangle | 2,000,000 | Input triangles plus triangles collected after selection, including unchanged ones |
| Assessment | 600,000 | Nonmatching triangles examined and children examined after subdivision |
| Search | 9,000,000 | Tree nodes visited during nearest-point and projection searches |
| Point-to-triangle | 2,000,000 | Exact distance tests at tree leaves and against individual candidate faces |
| Projection | 150,000 | Candidate triangles plus vertices of pending polygons tested against them |
| Refinement | 12,000 | Queued triangles that the other surface does not cover at the proved distance, taken for the tolerance projection or subdivision |

If another operation would exceed a limit before a verdict is proved, the row gives `no_evidence` and names the exhausted budget. The comparison remains undecided. The limits count work, so elapsed time varies with the machine and the complexity of exact coordinates. Reading the deliveries and running other checks are separate costs.

This project measured the following times during development with Python 3.14 on one Windows laptop. Each generated open sheet was 48 mm long with 409,600 triangles. The check compared the first half at a tolerance of 0.15 mm after flipping every diagonal. The agreeing pair needed 410,240 triangle assessments across both directions and no tree search or refinement. The coordinate extrema proved the larger shift exceeded tolerance.

| Generated pair | Reading both GLBs | One check after reading | Verdict |
| --- | ---: | ---: | --- |
| Raised by 0.004 mm | 19.87 s | 6.77 s | `pass` |
| Raised by 0.35 mm | 19.99 s | 2.51 s | `fail` |

On the same Windows laptop this project also resampled a generated 48 mm sheet from 204,800 to 205,440 triangles, changed the diagonals and raised it by 0.003 mm. Reading both GLBs took 10.65 s. The check passed in 5.35 s after reading, with 410,880 assessments and no tree search or refinement. The assessment budget leaves room for both directions at this density plus local subdivision where needed.

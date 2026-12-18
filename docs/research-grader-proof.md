# Proving the grader's promise

18 December 2026 · Research snapshot · [Grading rules](../eval/README.md) · [Grader decision](adr/0023-independent-grader.md)

**Strengthen the tests first, because that is where the defects were. To prove the promise, have the grader write down why each verdict holds and let a small separate checker confirm it.** Then prove that checker, not the grader. The search code in [`distance.py`](../eval/tools/distance.py) can then contain any bug without a wrong `pass` or `fail` getting past the checker, as long as the checker is right and sees the right triangles and limits. The first table weighs what a step would have caught against its cost. The second is about the proof alone.

| What to do first | Would have caught, of the seven findings [below](#what-has-to-be-proved) | Cost (estimate) |
| --- | --- | --- |
| 1. **Property and differential tests** | Three, among them the most serious: OBJ reading, rounded seats, spent budget. Two more in part or with a test aimed at them | One pull request |
| 2. **Certificates** for `surface_error` | None. They insure against a wrong bound, which nobody has seen. Finished trials used only the [simplest bounds](#which-rules-settle-real-comparisons) | One pull request for those bounds, two or three more for the rest |
| 3. Mutation tests | One likely, one possible. Best aimed at the checker once it exists | One pull request |

| What it takes to prove the promise | Why |
| --- | --- |
| 1. **Certificates** | The only route that can check every real grade. Tests check chosen examples, and no test proves a bound. |
| 2. **A proof of the checker** in Lean, Dafny or Isabelle | Turns "small enough to read" into a theorem. The tools are [tied](#established-proof-tools) until a small comparison. |
| 3. Independent reading of files and limits | A certificate says nothing about the wrong triangles or the wrong limit. |
| Not advised: a proof of the whole grader | About 17,000 lines of proof by the estimate [below](#effort), mostly for search code that certificates make harmless. |
| Not advised: a Rust port, the Python as written, or Rattle | Verus needs a trusted or very young big-integer library. No Python tool found here can state the theorem. Rattle runs only on Linux and is an unmaintained preview. |

**First step, one pull request.** Add the five properties under [Stronger testing](#stronger-testing). Those for OBJ comments, seats and flat sheets must each fail on the grader as it was before pull request 47, 48 or 57 fixed the defect. The [first certificate pull request](#the-first-certificate-pull-request) follows.

## What has to be proved

The promise has three layers. They need different evidence.

1. **The rule.** The written rule measures what the brief asks for. No tool can prove this. People and reviewers decide it.
2. **The input.** The integers in memory are the triangles in the file, after transforms, selection and clipping.
3. **The bound.** Every reported interval encloses the true value, and the verdict follows from the interval.

`no_evidence` is never a wrong verdict. A proof of layer 3 therefore says nothing about a grader that gives up too early.

**The reviews found no wrong bound.** This project's [pull request 47](https://github.com/millZach/Matterwright/pull/47), [48](https://github.com/millZach/Matterwright/pull/48), [57](https://github.com/millZach/Matterwright/pull/57) and [issue 50](https://github.com/millZach/Matterwright/issues/50) record defects in the other layers and in completeness. Certificates insure against the worst defect, which has not been seen. Tests address the defects that have.

| Finding | Layer | Certificate | Proof of the whole grader | Property or differential test | Mutation test |
| --- | --- | --- | --- | --- | --- |
| 47: text after a lone carriage return in an OBJ comment became geometry | Input | No | Only if the line rule is in the theorem | **Yes**, if comments are generated with every line separator | No |
| 47 and 50: `--out` could replace an input under another spelling | Outside | No | No | Only with a test aimed at paths | No |
| 48: a good seat failed when stored heights were rounded | Rule | No, the old rule was followed | No, for the same reason | **Yes**: one float32 step must not turn a seat into a miss | No |
| 48: a fold of zero thickness passes `footprint` | Rule | No | No. Writing the theorem may raise the question | No | No |
| 48: tests missed rounded supports and the limits of the fallback | Tests | No | Not needed | Partly | **Likely** |
| 57: covered triangles spent refinement rounds, so a flat sheet ended as `no_evidence` | Completeness | No | Only with a second theorem about budgets | **Yes**, against the previous version, or with small budgets | Possible |
| 57: a distance within about 10⁻⁶⁰ of a limit (the decimal places kept by the code) ends as `no_evidence` | Completeness | No | Only with that second theorem | Unlikely | No |

These entries are this note's judgment. Nobody has replayed the old defects. The other notes on issue 50 concern cost, duplicated code and the assignment checker. No route here addresses them.

## Certificates

A certifying algorithm returns a witness with each answer, and a checker confirms that the witness proves the answer. [McConnell, Mehlhorn, Näher and Schweitzer](https://people.mpi-inf.mpg.de/~mehlhorn/ftp/CertifyingAlgorithms.pdf) argue that for complex tasks only such algorithms are satisfactory. They report that the planarity test of the LEDA 2.0 library was wrong. LEDA has since gained checkers for its matching, network and basic geometric algorithms.

- **Checkers are small.** The same paper gives 26 lines for the checker of a 280-line matching module, and 130 for a 900-line planarity module (reported by that project).
- **Small is not proved.** A later group verified three LEDA checkers and [found the matching checker incorrect](https://arxiv.org/pdf/1301.7462). It did not test that the matching was a subset of the graph's edges. This is the argument for proving the checker.
- **The pattern scales.** The [LRAT format](https://arxiv.org/abs/1612.02353) adds hints to SAT solver proofs so that checkers certified in Coq and ACL2 can validate them fast.

### Upper bound: every point of A is near B

Let `D` be the squared limit. The checker walks A's triangles in its own order and needs one witness tree for each, so no triangle can be skipped. Everything is integer arithmetic once denominators from cuts and clipping are cleared. There is no square root, no nearest-point search and no spatial tree.

```text
near(S, witness):                          # S is a triangle with corners p0, p1, p2
  Face(t, W)         W has one row (a, b, c) per corner, integers >= 0, k = a+b+c > 0
                     with target triangle t = (t0, t1, t2) require for each corner
                     |k*p - (a*t0 + b*t1 + c*t2)|^2 <= D*k^2
  Corner(q0, q1, q2) three points of B, each a triangle corner or a row as in Face
                     e = longest squared edge of S, d = largest |pi - qi|^2
                     require e + 3*d <= 3*D  and  12*e*d <= (3*D - e - 3*d)^2
  Cut(edge, m, n, left, right)
                     split that edge at m/n with 0 < m < n, then check both halves
```

**One identity carries both rules.** For weights `wi >= 0` that add up to 1,

```text
sum wi*|di|^2 - |sum wi*di|^2  =  sum over i<j of wi*wj*|di - dj|^2  >=  0
```

- **Face.** Take `di = pi - qi`, where `qi` is the point of triangle `t` given by row `i`. A point of S and the point of `t` with the same weights differ by `sum wi*di`, whose squared length is at most the largest `|di|^2`.
- **Corner.** Take `di = pi - x` for a point `x` of S. The left side is the mean squared distance to the corners, at most one third of the longest squared edge. Some corner is that close, and its point `qi` is at most `sqrt(d)` further. The test is `sqrt(e/3) + sqrt(d) <= sqrt(D)`, squared twice so that no root is needed. The checker computes `e` and `d` for each triangle. One shared pair of bounds in a header would be wrong: a triangle with long edges and exact witnesses and one with short edges and distant witnesses can each pass alone and fail together.
- **Cut.** The two halves cover S by construction.

Nearly every bound in today's grader is one of these.

| Step in `distance.py` | Witness |
| --- | --- |
| Pairing equal counts of sorted triangles, or a matching face | `Face` with the matching corners |
| The diagonal of the common box | `Face` with one fixed corner of B for all three rows |
| One target triangle near all three corners | `Face` with the nearest points as weights |
| Nearby vertices, or nearest points with the edge term | `Corner` |
| Two triangles recognized as one parallelogram | `Cut` along the other diagonal, then `Face` |
| Projection covering | `Cut`s along the prism edges, then `Face` for each piece |
| Bisection | `Cut` at 1/2 |

**Strict slack is always provable.** If the true distance is below the limit, small enough pieces each fit one target triangle, so `Cut` and `Face` suffice. This is this note's argument and is not machine-checked. At exact equality a finite witness can fail to exist. The grader would keep answering `no_evidence` there, or pass with the row marked uncertified.

### Lower bound: one point of A is far from all of B

```text
far(p, groups):   p = (a*s0 + b*s1 + c*s2) / k on a named triangle s of one surface,
                  integers a, b, c >= 0 with k = a+b+c > 0
                  every triangle of the other surface is in a group with an integer direction u
                  for each of its corners q:  u.(q - p) > 0  and  (u.(q - p))^2 > D*|u|^2
```

Each corner lies beyond a plane at distance more than `sqrt(D)` from `p`, so the whole triangle does. One direction often serves the whole surface, for example when a bounding box moved. The condition `u.(q - p) > 0` also rules out `u = 0`, which would satisfy the second one with `>=`. The surface of `p` can be either one, since the distance is symmetric.

### What each verdict needs

The checker must use the same limits as `grade.py`. For a length range, [`accepted`](../eval/tools/grade.py) widens the limits by the export allowance, which can involve an irrational square root. The *inner* limits use its lower bound and decide a `pass`. The *outer* limits use its upper bound, are widened again to the printed decimals, and decide a `fail`. Elsewhere the two are equal. The value is the largest distance over all pairs of parts and both directions.

| Verdict | Limits | Witness |
| --- | --- | --- |
| `pass` | Inner upper limit at least 0 | `near` for **every** pair in **both** directions, `D` = inner upper limit squared |
| | Inner lower limit above 0 | Also `far` for **one** pair in **one** direction, with `>=` in the second condition, `D` = inner lower limit squared |
| `fail` above | Outer upper limit at least 0 | `far` for **one** pair in **one** direction, `D` = outer upper limit squared |
| | Outer upper limit below 0 | None. Every distance exceeds it |
| `fail` below | Outer lower limit above 0 | `near` for **every** pair in **both** directions with `<` in place of `<=` against `D`, `D` = outer lower limit squared |
| `fail`, one surface empty | Any | The two triangle lists of that pair, one empty |

**Never square a negative limit.** With `min: 0` and an allowance, the outer lower limit is negative. Its square is positive, and a checker that used it would confirm a `fail` for two identical surfaces. A lower limit at or below 0 asks nothing and can never cause a `fail`.

**Two empty surfaces have distance 0.** Clipping can leave nothing on either side. That pair then satisfies `near` without a witness and can never supply `far`. It does not make the row a `pass`. The limits and the other pairs still decide.

**The strict `near` is sound** because there are finitely many records, so the largest of their bounds is also below `D`. No current assignment sets a lower limit above zero on this check. The slack allows small weights in place of exact nearest points. The printed interval stays uncertified this way. To certify it too, run the same rules at its two ends, with `>=` in `far`. Those witnesses need finer weights and sometimes more pieces.

### Which rules settle real comparisons

This project **measured** this on 18 December 2026 with a throwaway instrumented copy of the grader at `e81d363`. It counted the rule that settled each source triangle, in both directions. Statuses and values on the trials matched the unmodified grader. The test rows come from 38 tests chosen by reading, not from the whole suite.

| | Finished trials | Grader tests |
| --- | ---: | ---: |
| Rows that reach the distance code | 14, all `pass` | 135: 116 `pass`, 13 `fail`, 6 out of budget |
| `pass` rows that need only `Face` and the parallelogram `Cut` | 14 of 14 | 100 of 116 |
| `pass` rows that need `Corner` / projection / bisection | 0 / 0 / 0 | 1 / 13 / 3, one needs the last two |
| Source triangles in `pass` rows | 589,292 | 11,072 |
| Same triangle on both sides | 5,760 | 6,464 |
| Pairing of the sorted triangles | 583,532 | 124 |
| Nearby vertices that form a target face | 0 | 8 |
| Parallelogram / one target triangle | 0 / 0 | 88 / 46 |
| Nearby vertices with the edge term (`Corner`) | 0 | 4,096, all in one dense test |
| Projection / bisection | 0 / 0 | 226 / 20 |

- **Real revisions kept their triangles.** Four rows compared identical surfaces, and pairing settled the other ten. The nearest-point search, projection and bisection never ran.
- **The sample is narrow.** The rows come from nine trials on `measured-locator` (4), `organic-molar` (4) and `organic-poppy` (6), each comparing a first delivery with its revision. Two more finished trials have no revised delivery. No row failed, and none compared a mirrored, supplied or newly meshed surface.
- **Mirrored and supplied surfaces appear only in tests.** Projection was needed in 6 of 24 mirrored `pass` rows and 3 of 33 supplied ones. Ten tests grade hand-made models against eight of the nine assignments. Their ten mirrored city rows matched triangle for triangle, because the model was built as an exact mirror. Two of their 14 passing supplied rows needed projection. `verify_targets.py` checks the assignments' constants and reaches no surface comparison.
- **The failures.** Twelve lie above the limit and `far` covers them. Box extremes proved seven, with one direction each. A nearest point proved three and a point found by bisection two. Those five need a direction for each target triangle, an extra pass. The last one lies below a lower limit and needed projection.

### Size and cost

All figures for 400,000 triangles are **estimates** for two surfaces of that size, so 800,000 source triangles in both directions.

| Witness | Bytes each | Total | Checking in Python |
| --- | ---: | ---: | ---: |
| `Face` at three corners of its target, one index and their order | 5 | 4 MB | about 0.3 s |
| `Corner`, three 4-byte corner references | 13 | 10 MB | 0.7 to 0.9 s |
| `Corner`, three points given by weights | 31 | 25 MB | not measured |
| `Face`, one 4-byte index and nine 2-byte weights | 23 | 18 MB | 1.3 to 1.5 s |
| Four pieces per triangle, three `Cut`s | about 104 | 83 MB | 5 to 6 s |
| `far`, one shared direction | under 100 in all | under 1 KB | about 0.2 s |
| `far`, a separate direction for each triangle | 12 | 5 MB | about 0.2 s |

This project measured the per-record cost for this note with a throwaway script. It used 125,000 triangles with coordinates of about 32 bits, on one Windows laptop with Python 3.14 while other work was running. The best of three runs was 0.8 to 1.1 µs for `Corner` with the test above, 1.5 to 1.9 µs for `Face`, 0.35 µs for `Face` at three corners and 0.4 to 0.6 µs for `far`. An earlier independent run gave 1.9 µs for a `Corner` loop with shared bounds, against 0.7 here. The two loops do the same work and take the same time on the same data. The other data set has no zero differences and stores every point separately, which explains 0.9 against 0.7. The rest did not recur when the same script ran again (0.9), so other load on the machine is the likely cause. The table multiplies those figures. Decoding, wider coordinates and the fractions that clipping creates will add to them. For scale, this project [measured](../eval/README.md#surface-comparison-cost) 10 to 20 s to read both files of a similar pair and 2.5 to 7 s for its check.

The checker can read witnesses as a stream, so a large one need not sit in memory. **Producing witnesses has no measured cost yet.** It cannot be measured before it is built. The grader sorts the triangles and settles them out of order, so recording needs an index back to the checker's order. The first certificate pull request must report added time and peak memory, with recording on and off, for a generated sheet of 409,600 triangles moved by 0.003 mm (pairing) and by more than the tolerance (`far`). The pull request that adds `Corner` must repeat it for the resampled pair in the [cost table](../eval/README.md#surface-comparison-cost).

### What stays trusted

- The checker, until it is proved, and the integers it computes with. A fault in the parser of the *witnesses* can only cause a refusal, because the rules hold for any witness. A separate process also needs a parser for the *triangles and limits*, and that one is trusted.
- **The same triangles on both sides.** Reading, part selection, transforms, reflection and clipping happen before the certificate. A checker that reuses `glb.py`, `obj.py` and `clip` inherits their bugs. The OBJ finding of pull request 47 would have passed straight through. The paper's [section 6.2](https://people.mpi-inf.mpg.de/~mehlhorn/ftp/CertifyingAlgorithms.pdf) warns about this point.
- **The limits.** `D` rests on more than the check file. The allowance uses the largest stored coordinate, which the reader keeps from before the node transforms, and the boxes of the uncut parts. `ratio` uses the diagonal of the first delivery. Both need the common grid, the unit factors and the rounded square roots of `sqrt_bounds`. A checker that takes `D` from the grader trusts all of it.
- **The compiled program.** See [big integers in Lean](#established-proof-tools).

The 417,792-triangle pair that runs out of budget, as measured in [pull request 57](https://github.com/millZach/Matterwright/pull/57), stays undecided. A certificate records a proof that the grader found. It does not find new ones.

### The other check kinds

| Kind | Witness | Worth it? |
| --- | --- | --- |
| `extent`, `compare` | The vertex that attains the extreme | No. A second independent scan is as short as a checker. |
| `shells`, `volume` | A label, a tree parent and an orientation sign for each triangle | Yes. Check the labels across edges, check that paired edges oppose, then add up determinants. |
| `boundaries`, `handles` | The same labels, the sorted edges and the loops | Later. Edges split at a vertex need care. |
| `clearance`, `contacts` | Zero: a shared point, or a ray count for containment. Positive: two points, and a separating direction for each pair of boxes | Yes, after `surface_error`. The box pairs need a tree. |
| `contacts` on a plane | `Cut` trees in two dimensions, each piece inside one kept overlap. A miss is one uncovered point | Yes. Uses the same covering idea. |
| `contours`, `occupied`, `radial_error`, widest section | Loops with crossing counts, or the list of events with a bound between neighbors | Later. Proving that no loop or event is missing is most of the work. |

### The first certificate pull request

1. Add the checker with `Face`, `Cut` and `far`, standard library only. An estimated 150 lines that share no code with `distance.py`.
2. Compute inner and outer limits by the table under [What each verdict needs](#what-each-verdict-needs), including negative limits, empty surfaces and several pairs.
3. Record witnesses in `hausdorff2` behind an optional argument that defaults to off. Cover every `fail` above the limit, and each `pass` settled by matching or paired faces, a parallelogram or one target triangle. Emit `far` for a `pass` with a lower limit above zero. Two test rows need that, and one axis direction serves both.
4. Check witnesses for the surface comparisons that the existing tests already run. Count certified and uncertified rows and triangles.
5. Corrupt each field in turn. The checker must refuse every one. *Geometry:* a wrong index, a negative weight, `k = 0`, a cut outside its edge, `u = 0`, a negative `u.(q - p)`, a limit one step too small. *Completeness:* a triangle missing from `near` or from the groups of `far`, a duplicate index that hides a skipped one, a missing direction, a missing pair of parts. *Types:* a boolean or a float where an integer belongs.

**Expected coverage.** All 14 real `pass` rows. In the tests, 100 of 116 `pass` rows, which hold 6,224 of 11,072 source triangles (56%, or 89% without the one dense test), and the 12 `fail` rows above the limit.

**Later.** The second pull request records projection and adds the strict `near` for a `fail` below a lower limit, whose only example needs projection. `Corner` and bisection follow, for dense surfaces that were meshed again. After that `grade.py` can mark each row as certified. Making an uncertified `pass` count as `no_evidence` is a separate decision, to take once the share of certified rows is known. **Estimate:** 300 to 500 changed lines including tests, one sitting for an agent and one review. Each kind added later is of similar size.

## Established proof tools

Proving only the checker changes the cost of every tool below. The statement needs no heap, tree, cache or budget.

```text
theorem near_sound (A B : List Triangle) (D : ℚ) (w : List Witness)
    (h : checkNear A B D w = true) :
    ∀ x ∈ surface A, ∃ y ∈ surface B, dist x y ^ 2 ≤ D
```

This sketch has not been checked by Lean. Two uses of it, one in each direction, are the two hypotheses of Mathlib's [`hausdorffDist_le_of_mem_dist`](https://github.com/leanprover-community/mathlib4/blob/master/Mathlib/Topology/MetricSpace/HausdorffDistance.lean). The lower bound follows from `infDist_le_hausdorffDist_of_mem` in the same file.

Licenses, releases and activity come from each project's own pages or repository on 18 December 2026. All six projects show a commit or release in 2026. Success rates are reported by the linked papers.

| Tool | License | Latest release | Windows | Material to build on | Models writing proofs |
| --- | --- | --- | --- | --- | --- |
| [Lean 4](https://github.com/leanprover/lean4), [Mathlib](https://github.com/leanprover-community/mathlib4) | Apache-2.0 | v4.37.1, 17 December 2026 | [Built and tested in its CI](https://lean-lang.org/doc/reference/latest/platforms/) | Hausdorff distance, [convexity of distance on a hull](https://github.com/leanprover-community/mathlib4/blob/master/Mathlib/Analysis/Normed/Module/Convex.lean), rationals, [arbitrary-precision integers](https://lean-lang.org/doc/reference/latest/Basic-Types/Integers/) in compiled code | [27%](https://arxiv.org/pdf/2509.22908) of 2,361 tasks. Best single model 18% |
| [Rocq](https://github.com/rocq-prover/rocq) | LGPL-2.1 | 9.3.1, 15 December 2026 | [Through the Rocq Platform](https://rocq-prover.org/install) | [Exact rationals](https://github.com/rocq-prover/stdlib/blob/master/theories/QArith/QArith_base.v). [Flocq](https://flocq.gitlabpages.inria.fr/) (LGPL) and [CoqInterval](https://coqinterval.gitlabpages.inria.fr/) (CeCILL-C) concern floating point and real inequalities, which exact arithmetic avoids | [32%](https://arxiv.org/abs/2412.14063) of a benchmark of existing projects |
| [Isabelle/HOL](https://isabelle.in.tum.de/) | BSD-style | Isabelle2026, October 2026 | Yes | [Distance to a set](https://isabelle.in.tum.de/library/HOL/HOL-Analysis/Elementary_Metric_Spaces.html), [intervals](https://isabelle.in.tum.de/library/HOL/HOL-Library/Interval.html), [affine arithmetic](https://www.isa-afp.org/entries/Affine_Arithmetic.html) | [65.7%](https://arxiv.org/abs/2303.04910) of 6,336 theorems, two tools together |
| [Dafny](https://github.com/dafny-lang/dafny) | [MIT](https://github.com/dafny-lang/dafny/blob/master/LICENSE.txt) | v4.11.0, 25 August 2025 | [Tested on Windows Server](https://dafny.org/latest/Installation) | Exact `int` and `real`. No distance library found | [82%](https://arxiv.org/pdf/2509.22908) of 2,161 tasks. Best single model 68% |
| [F*](https://github.com/FStarLang/FStar) | Apache-2.0 | v2026.12.06 | [Yes](https://github.com/FStarLang/FStar/blob/master/INSTALL.md) | Modules for rationals. [Reals exist only in proofs](https://github.com/FStarLang/FStar/blob/master/ulib/FStar.Real.fsti) | Its README calls agents proficient. No figure found |
| [Why3](https://www.why3.org/) | [LGPL-2.1 with a linking exception](https://gitlab.inria.fr/why3/why3/-/raw/master/LICENSE) | 1.9.0, October 2026 | Not established | [Real arithmetic theory](https://www.why3.org/stdlib/real.html), extraction to OCaml | Nothing found |

**No verified point-to-triangle distance or triangle-mesh Hausdorff distance turned up.** This covers Mathlib's file, the two geometry lists of Isabelle's Archive ([mathematics](https://www.isa-afp.org/topics/mathematics/geometry/), [algorithms](https://www.isa-afp.org/topics/computer-science/algorithms/geometry/)) and a few GitHub code searches. It is not a proof of absence. The certificate avoids the gap, because its checker computes no nearest point.

**Lean, Dafny and Isabelle are tied for the checker.** In all three the checker would run as its own process on the witness file, with the Python checker as a fast second opinion. The differences pull in different directions.

| | Lean 4 | Dafny, compiled to C#, Go or Java | Isabelle/HOL |
| --- | --- | --- | --- |
| Statement | Refers to Mathlib's Hausdorff distance, which this project did not write | A hand-written squared distance, short and easy to review | Refers to the library's distance to a set |
| Trusted for the proof | The kernel. The manual explains how to [list the axioms](https://lean-lang.org/doc/reference/latest/ValidatingProofs/) and compare a proof with a fixed statement | The verifier and its solver | The kernel |
| Trusted to run it | Lean's compiler and runtime | Dafny's translator, then that language's compiler and [big integers](https://github.com/dafny-lang/dafny/blob/master/Source/DafnyRuntime/DafnyRuntime.cs) | The [code generator](https://isabelle.in.tum.de/doc/codegen.pdf) to SML, OCaml, Haskell or Scala, then that compiler |
| Model record | Weakest of the three languages in the study below | Strongest there | Older models, not comparable |

Dafny's manual calls its Python compiler [still under development](https://dafny.org/latest/DafnyRef/DafnyRef). It does not say that of C#, Go or Java, and lists unbounded integers and reals for all three. **To break the tie, have an agent prove the `Face` and `Corner` rules in each tool in one sitting.** Prefer Lean if it succeeds there, because its statement leaves the least to review. Otherwise take the tool that succeeds.

**Big integers in Lean.** The stable v4.37.1 [links GMP statically](https://github.com/leanprover/lean4/blob/v4.37.1/script/prepare-llvm-mingw.sh) into compiled programs. Lean's own [license file](https://github.com/leanprover/lean4/blob/v4.37.1/LICENSES) gives GMP as LGPL-3.0. On 8 December 2026 Lean [replaced it](https://github.com/leanprover/lean4/pull/16240) with arithmetic written and proved correct in Lean. The release candidate v4.38.0-rc1 no longer builds against GMP. This project links LGPL code dynamically or runs it in a separate process. Waiting for v4.38 avoids the question and removes GMP from the trusted parts. With v4.37, the checker must stay a separate process, and anyone who ships the program must also meet the LGPL's terms for a static link.

**Model figures need care.** The [same study](https://arxiv.org/pdf/2509.22908) compares Lean, Dafny and Verus on different task sets, with models from 2025. Its headline rates count a task as solved if any of nine models solved it. Every model had five attempts per task in all three languages, and ten on the big-number tasks. An [earlier Lean benchmark](https://arxiv.org/abs/2505.23135) reported 4.9% from a single trial per task. Nobody has tested this project's agents on any of these tools. The LRAT and LEDA work shows that people have verified checkers of this shape. It does not show how long a model needs.

### Effort

Every proof size here is an **estimate**. The [LEDA checker study](https://arxiv.org/pdf/1301.7462) reports on average 6.7 lines of annotation and proof for each line of C. It also reports several months to build the framework and finish the first example.

At that ratio the checker of about 150 lines needs about 1,000 lines of proof. `distance.py` and `geometry.py`, with 540 lines, need about 3,600. All nine grader modules, with 2,514 lines, need about 17,000. This note counted the existing lines, without tests. The ratio comes from graph algorithms in C with other tools, so it gives the order of magnitude only. Agents would write and repair the proofs. The second model would review the statement and the definitions. The proof assistant checks the rest.

## Verifying the Python as it is

| | [Nagini](https://github.com/viperproject/nagini) | [CrossHair](https://github.com/pschanely/CrossHair) |
| --- | --- | --- |
| What it does | Proves contracts on statically typed Python | Searches for counterexamples with symbolic inputs |
| License | MPL-2.0 | [MIT for most files](https://github.com/pschanely/CrossHair/blob/main/LICENSE), with Apache and PSF parts |
| Latest release | v1.3.1, 6 July 2026 | v0.0.118, 11 December 2026 |
| Platform | Linux and Windows, Python 3.12 to 3.14, Java | Linux, macOS and [Windows](https://github.com/pschanely/CrossHair/blob/main/.github/workflows/test_crosshair.yml), tested there on Python 3.11 and 3.15 |
| `Fraction` | No model found in its source | [Built from two symbolic integers](https://github.com/pschanely/CrossHair/blob/main/crosshair/libimpl/fractionlib.py) |
| Loops over large lists | Loop invariants and [quantifiers over lists](https://github.com/viperproject/nagini/wiki) | Runs the loop on each path it explores |
| Limit | Needs type annotations and contracts for everything called | "[The absence of a counterexample does not guarantee that the property holds](https://github.com/pschanely/CrossHair/blob/main/doc/source/limitations.rst)" |

**Nagini cannot state today's theorem without first modeling rationals.** The grader also uses `heapq`, `lru_cache`, generators and closures, which would need contracts or replacement. A checker on plain integers and lists is a realistic target, with nonlinear integer facts left to its solver. A [2025 study](https://arxiv.org/pdf/2503.14183) verified 66% of 106 HumanEval programs in Nagini in its easiest mode, and 15% in its hardest.

**CrossHair is a test tool.** It fits small pure functions such as `radius`, `corner_bound` and `decimal_interval`, and can [compare two versions of a function](https://github.com/pschanely/CrossHair/blob/main/README.md). By estimate that is one small pull request. Nagini on the checker would take an effort similar to Dafny, with less published experience. Of the review findings, Nagini would have caught the same ones as any whole-grader proof. CrossHair would probably have caught none, because they involve file parsing, whole meshes or paths.

## Porting the core to Rust

| Tool | Proves | License | State on 18 December 2026 | Windows |
| --- | --- | --- | --- | --- |
| [Verus](https://github.com/verus-lang/verus) | Full functional contracts, with a solver | MIT | Release 0.2026.12.13. "[Features may be broken and/or missing](https://github.com/verus-lang/verus/blob/main/README.md)" | [Yes](https://github.com/verus-lang/verus/blob/main/INSTALL.md) |
| [Creusot](https://github.com/creusot-rs/creusot) | Full functional contracts, through Why3 | LGPL-2.1 | v0.16.0, 2 December 2026 | Not mentioned in the [guide](https://guide.creusot.rs/installation.html) |
| [Prusti](https://github.com/viperproject/prusti-dev) | Contracts and absence of panics | MPL-2.0, per its README | A self-described prototype. Last release August 2023, commits in December 2026 | Yes |
| [Kani](https://github.com/model-checking/kani) | Properties up to a bound on loops | Apache-2.0, per GitHub | 0.68.0, September 2026 | [No](https://github.com/model-checking/kani/blob/main/docs/src/install-guide.md). Linux and macOS only |

**Big integers are the obstacle.** Verus has unbounded integers, but [only in proofs](https://verus-lang.github.io/verus/guide/integers.html). They cannot be compiled. Running code needs a library whose contract is trusted or proved. One author publishes a verified [big integer](https://github.com/Phylliida/verus-bigint) and [rational](https://github.com/Phylliida/verus-rational) library for Verus under MIT. Both date from February 2026 and had at most one star. This note did not run or audit them. A search of Creusot's library folder found no big integer. Fixed-width integers would suffice only with a proved size limit. The checker multiplies coordinates by weights and squares the result. Files whose coordinates do not fit would get no certificate. Clipped vertices carry their own denominators and are the first to overflow. Kani [cannot handle unbounded loops](https://model-checking.github.io/kani/tutorial-loop-unwinding.html), so it could check one `Face` record but not the walk over a surface.

What would be proved is the Rust code. What stays trusted is the verifier, its solver, the Rust compiler and the reader. Models do better in Verus than in Lean on [one benchmark](https://arxiv.org/abs/2509.22908) (44% of 2,166 tasks, best single model 31%), and [AutoVerus](https://arxiv.org/abs/2409.13082) reports over 90% of 150 other tasks. Nothing comparable turned up for the other three. A port of the checker alone is an estimated 300 lines of Rust and 1,000 to 2,000 of proof. A port of the full distance code is several times that. It would replace a grader that works, and catch the same findings as any whole-grader proof.

## Rattle

[Rattle](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56) is a Rust-like language whose functions carry contracts written in a proof assistant, AnTT. Published on 17 December 2026 under Apache-2.0, it describes itself as a research preview that is "not maintained and not accepting contributions". This note read revision `3237c14` and built nothing.

- **What it proves.** Contracts hold for the compiler's intermediate form, and its backend is proved down to the bytes of the executable for programs without foreign code.
- **What it trusts.** The [threat model](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/THREAT_MODEL.md) lists AnTT, the front end, the definitions, the models of the processor and Linux, the build and the `rattle` program itself. It says the front end "silently miscompiles some programs", and that a proof describes the code the front end produced.
- **Platform.** It [supports only x86-64 Linux](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/README.md). Building it from source takes four to six hours on 12 cores with 32 GiB of memory, as the project reports. The grader has to run on Windows, so this alone rules it out today.
- **Arithmetic.** AnTT has [rationals, real numbers](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/antt/lib/README.md) and a [translation of nearly all of Mathlib](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/antt/mathlib/README.md), including the [Hausdorff distance file](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/antt/mathlib/third_party/mathlib/src/Topology/MetricSpace/HausdorffDistance.antt). A code search found no big integer type in Rattle itself. It would have to be written and proved first.
- **Maturity of the proof checker.** AnTT's [overview](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/antt/docs/overview.md) says its main kernel was written this month and "may have holes". It records false statements accepted through its cache.
- **Models.** The project is built for agents and ships [two](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/skills/rattle/SKILL.md) [skills](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/skills/antt/SKILL.md) for them. The Rattle skill tells an agent to expect twenty runs or more when closing goals. No independent success rate was found.

A contract for the checker could read as follows, based on the [guide](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/GUIDE.md) and the [AnTT primer](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/antt/docs/primer.md). It is a sketch that no tool has checked. `Rational`, `specs.Near` and the witness type do not exist.

```text
#[total]
pub fn check_near(a: &[Triangle], b: &[Triangle], d: &Rational, w: &[Witness]) -> bool
    ensures { result ≡ true → specs.Near a.now b.now d.now }

Near A B D = (x : Point) → x ∈ surface A → ∥ (y : Point) × (y ∈ surface B) × (dist2 x y ≤ D) ∥₁
```

**The ray tracer is the useful lesson.** Its [specification](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/examples/ray_tracer/README.md) works over real numbers and describes the set of images allowed within a tolerance. The program computes in floating point. Its proof bounds the rounding error of each operation and shows that the total stays inside the tolerance. Matterwright's exact arithmetic makes that step unnecessary. The heuristic that partitions the scene has no contract at all, since a poor choice gives a slow image and never a wrong one. Certificates apply the same split: leave the search unproved and check its result.

**Cost.** In its simple version, the ray tracer has 9 KB of source and 57 KB of proof files. The fast one has 90 KB and 390 KB. This project counted file sizes at that revision through the GitHub API. By estimate, a port of the checker would need the same proofs as Lean, plus big integers. Rattle would have caught the same findings as any whole-grader proof. Look again if it gains Windows support, a maintainer and an outside audit.

## Stronger testing

**This comes first.** It proves nothing. It covers the readers, the seat rules and the budgets, where the real findings were.

- **Property tests.** [Hypothesis](https://github.com/HypothesisWorks/hypothesis) generates inputs and shrinks failures. It is [MPL-2.0](https://github.com/HypothesisWorks/hypothesis/blob/master/LICENSE.txt), needs Python 3.11 and released v6.177.1 on 17 December 2026. As a test dependency it is neither copied nor shipped. Useful properties:
  - Reordering or splitting triangles, or swapping A and B, never turns `pass` into `fail`.
  - Text in an OBJ comment never changes the geometry.
  - A change of one float32 step inside the allowance never turns a seat into a miss.
  - Smaller budgets can turn a verdict into `no_evidence` and never into the opposite verdict.
  - A flat sheet whose triangles are split or flipped still passes with a refinement budget of zero.
- **A second bound.** Sample each source triangle on a grid of rational points and compute each distance to B by brute force. The largest sample is a lower bound. Adding the grid spacing gives an upper bound, because distance to a set changes no faster than the point moves. The result must overlap the grader's interval. This is an estimated 50 lines without a library.
- **Differential candidates.**
  - The previous revision of the grader is free and would have caught the budget finding of pull request 57.
  - [CGAL](https://github.com/CGAL/cgal/blob/main/Polygon_mesh_processing/include/CGAL/Polygon_mesh_processing/distance.h) estimates the one-sided distance within a stated error. Its file is GPL-3.0-or-later or commercial, so it may only run as a separate program outside this repository. Avoid [libigl's `hausdorff`](https://github.com/libigl/libigl/blob/main/include/igl/hausdorff.h), whose own header says it checks only vertices and misses other cases.
  - [fast-envelope](https://github.com/wangbolun300/fast-envelope) (MIT) decides conservatively whether a triangle lies within a distance of a mesh. It is the closest existing tool to the upper bound here. A small C++ program around it can run separately. Its last commit was in June 2025.
  - [Z3](https://github.com/Z3Prover/z3) (MIT) or [SymPy](https://github.com/sympy/sympy) (BSD) can settle tiny cases exactly. Z3's guide warns that nonlinear real arithmetic is [very expensive and may return unknown](https://microsoft.github.io/z3guide/docs/theories/Arithmetic/).
- **Mutation tests.** They change the grader one small step at a time and count the changes that no test notices. [mutmut](https://github.com/boxed/mutmut) (BSD-3-Clause, 3.8.0, September 2026) runs on Windows, more slowly there, and uses pytest. [Cosmic Ray](https://github.com/sixty-north/cosmic-ray) (MIT, 8.9.0, November 2026) accepts [any test command](https://github.com/sixty-north/cosmic-ray/blob/master/docs/source/tutorials/intro/index.rst), including `unittest`, which this project uses.

**Estimate.** One pull request each for properties and mutation. At 16 s for a full test run, which this project [measured](https://github.com/millZach/Matterwright/pull/57), 500 mutants of `distance.py` and `geometry.py` would take a little over two hours. Run that by hand on GitHub Actions, never on each push. Mutating the new checker is the better first use, since every surviving change there is a hole in the proof chain.

## Open questions

- Does the share of simple `pass` rows hold for mirrored and supplied surfaces, and for an agent that meshes a part again? No finished trial shows it yet.
- Should the checker read the files with its own code? That would cover the input layer too, at the price of a second GLB and OBJ reader.
- Which of Lean, Dafny and Isabelle lets an agent prove the `Face` and `Corner` rules in one sitting?
- Issue 50 asks for a tighter bound on very dense moved surfaces. Any new bound that yields `Face`, `Corner` or `Cut` needs no new proof.

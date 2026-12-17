# 0017 · Named parameters and left-to-right chains

16 December 2026 · Status: Accepted

An agent needs to express a graph in a short tool call and locate a mistake in it. We compared two spellings of the same calls. Both keep ordered input labels and allow named parameters. Both let an agent omit intermediate names.

**A.** Separate arguments with spaces. Require parameter names. A pipe supplies the previous result as the next call's first input.

```text
units mm
raised=box size=[2,4,6] | translate offset=[0,0,3]
part body=raised

turned=mesh vertices=[[0,0,0],[2,0,0],[1,1,0],[0,1,0],[1,2,1]] faces=[[0,1,2,3],[3,2,4]] | scale factors=[1,2,1] | rotate angle=90
part wind_sail=turned

units cm
foot=box size=[8,5,1]
post=box size=[1,1,16] | translate offset=[0,0,8]
arm=box size=[14,1,1] | rotate angle=15 | translate offset=[2,0,16]
fin=box size=[2,0.5,5]
left=translate fin offset=[-3,-1,12]
right=rotate fin angle=-30 | translate offset=[7,1,11]
tip=translate fin offset=[2,0,10]
mobile=collect foot post arm left right tip serial=7 locked=true label="Wind harp"
part harp=mobile
```

**B.** Nest calls with commas and parentheses. Allow required parameters by position after inputs. Keep optional parameters named.

```text
units mm
raised=translate(box(size=[2,4,6]),offset=[0,0,3])
part body=raised

turned=rotate(scale(mesh([[0,0,0],[2,0,0],[1,1,0],[0,1,0],[1,2,1]],[[0,1,2,3],[3,2,4]]),factors=[1,2,1]),angle=90)
part wind_sail=turned

units cm
foot=box(size=[8,5,1])
post=translate(box(size=[1,1,16]),offset=[0,0,8])
arm=translate(rotate(box(size=[14,1,1]),angle=15),offset=[2,0,16])
fin=box(size=[2,0.5,5])
left=translate(fin,offset=[-3,-1,12])
right=translate(rotate(fin,angle=-30),offset=[7,1,11])
tip=translate(fin,offset=[2,0,10])
mobile=collect(foot,post,arm,left,right,tip,7,true,"Wind harp")
part harp=mobile
```

This project measured characters / proxy tokens on [box](../../examples/box.recipe.json), [sail](../../examples/sail.recipe.json) and an invented [twelve-call assembly](../../crates/mw-lang/tests/scripts/harp.recipe.json). The assembly's test operation takes one or more ordered meshes and requires an integer, a switch and text. The [scripts](../../crates/mw-lang/tests/scripts/) exercise A against the JSON identities. The box JSON pins `box` to version 2. Both scripts leave it unpinned, which resolves to the same identity.

| Script | JSON as written | Minified JSON | A | B |
| --- | ---: | ---: | ---: | ---: |
| Box | 257 / 115 | 199 / 115 | 76 / 29 | 76 / 33 |
| Sail | 426 / 191 | 303 / 191 | 152 / 89 | 136 / 92 |
| Wind harp | 1110 / 521 | 877 / 521 | 397 / 151 | 381 / 180 |

Normalize line endings to LF and trim outer whitespace per script. Count each alphanumeric run and each punctuation character, including underscores, separately (`[A-Za-z0-9]+|[^\sA-Za-z0-9]`). Ignore whitespace for tokens. Minification removes JSON whitespace outside strings. No model tokenizer was used. These counts cannot establish accuracy or retry cost.

Choose A. It used fewer proxy tokens in each case and lets chains grow without balancing nested calls. Dropping just the required names in A saved this project zero, four and six proxy tokens respectively. Positional arguments can silently swap two same-kind values and blur where repeated inputs end and text begins. Keep all parameter names. Let the registry decide which may be omitted.

Canonical output expands chains so every node retains a stable label, including shared or unused calls. Recompute source positions on parsing. Node IDs exclude both labels and positions. Revision IDs include labels and exclude positions. The stage 1 comparison with Python still needs independent tasks, actual model tokens, feedback and retries.

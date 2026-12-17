# mw-lang

Translate between tool-call text and `mw_core::Recipe` using the host's registry.
The library performs no evaluation or file access. Only tests use `mw-geom`.

```text
units mm
raised=box size=[2,4,6] | translate offset=[0,0,3]
part body=raised
```

## Host API

- `parse(source, registry) -> Result<Recipe, Error>` checks syntax, argument
  kinds, arity, explicit versions, names, input kinds and cycles. Pass the
  recipe to `Session::prepare` with the same registry to resolve omitted
  versions and defaults, check stored literals and compute identities.
- `print(&recipe) -> String` writes a valid recipe in sorted label order with
  explicit nodes. It retains pins, supplied parameters, unused calls, repeated
  inputs, unit labels, provenance and part aliases. Parsing this text sets
  fresh source locations. Use `print(&scene.recipe())` for pinned versions,
  explicit defaults and stored array references.
- `reference(registry) -> String` gives the agent the grammar and a signature
  per registered operation. A trailing `+` repeats the last required input.
  Kind names ending in a literal `+` use JSON quotes, as in `"mesh+"` for
  one input or `"mesh+"+` for one or more.

## Script rules

Write one statement per line. `#` begins a comment outside a JSON string.
Use `result=op input ... key=value ...`. Inputs are ordered result names.
Only parameters with defaults may be omitted. `op@version` pins the operation.
A pipe supplies the previous result as the next call's first input. The final
call gets the result name. Intermediate labels start at `_1` and skip authored
names. Define each result once. Forward references are allowed.

Use at least one `part name=result`. Optional `units mm` sets the unit label
(default `m`) without conversion. `input name=hexID` records provenance.
Names can be numbers or operation names. JSON-quote names that are empty,
contain whitespace or controls, or use any of `# " = | @ [ ] { } : ,`.

Values use the [core's JSON kinds](../../docs/architecture.md#recipe-json).
Arrays can span lines. A stored point or face array uses
`{"literal":"<64 hex digits>"}`. The parser checks the ID spelling only.
Operation-specific constraints such as positive lengths belong to evaluation.

## Diagnostics and limits

`Error` gives the line, column, offending spelling (`found`, empty at EOF),
`expected` and an optional `suggestion`. Coordinates start at one and columns
count Unicode scalar values. The parser sets each call's `location` to the
operation's `line:column` for errors during the current request. The core
omits locations when saving a revision, so reformatting a script preserves
its revision ID with the same parent. Unknown operations and keys suggest
the nearest registered name by edit distance, breaking ties lexically.

The parser keeps one token of lookahead, limits array nesting by parameter
kind and walks dependencies iteratively. Inline data still occupies memory
in the recipe until preparation. Comments and formatting are discarded.
See [the syntax comparison](../../docs/adr/0017-command-language.md) and
[examples](tests/scripts/).

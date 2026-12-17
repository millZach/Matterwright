# 0021 · Build Python recipes from the operation catalog

17 December 2026 · Status: Accepted

The [language comparison](../plan.md#stages) needs the same operations, revisions and evidence
in both hosts. Keep [mw-py](../../crates/mw-py/README.md) small. PyO3 exposes the registry as
JSON and an engine with one JSON request method. Release the interpreter lock while opening the
store and handling requests. Maturin builds a stable ABI wheel for CPython 3.11 and later on
each system. Leave ordinary Cargo builds with their usual linking for Rust tests.

PyO3's build script depends on `target-lexicon`, licensed `Apache-2.0 WITH LLVM-exception`.
The exception only adds permissions to Apache-2.0, and the crate runs at build time.
Following [the license check](0011-license-check.md), allow it for that crate and version only.

Generate scene methods at import and node methods for operations with inputs. Use the same
trailing underscore in methods and the guide for Python keywords and names reserved by the
builder or mesh inputs. Chaining supplies the first input. Check argument names, types and
arity when called and pin the catalog version. The engine supplies defaults and checks values
at `run()`. Allow one declaration per part name between run attempts, including failed runs.
Record each call's file name and line for errors raised by `run()` and omit the caller's directory.
The position enters neither the revision ID nor geometry IDs.
The [tests](../../crates/mw-py/tests/test_host.py) compare part identities, descriptions and
checks for the [gauge](../../examples/gauge.py), [bud](../../examples/bud.py) and
[echo trap](../../examples/echo.py) against the corresponding scripts.

Keep checks, regions, options and results as plain lists and dictionaries with the
[engine's field names](0020-engine-interface.md). Only a revision needs a handle for further
requests. Generate the guide from the catalog, Python signatures and engine reference.
Test the printed calls and the worked result against the installed wheel.

This project [measured release builds](../../crates/mw-py/README.md#measurements) on one Windows
laptop. Import took a median 53.37 ms. Subdividing to 2,048,000 quads gave a median peak
of 412.02 MiB in Python. With a helper, the peaks were 15.98 MiB for Python and 401.29 MiB
for the helper.
The helper limits memory held by the host while both processes still need system RAM.
The language choice awaits trials of accuracy, token use and retries.

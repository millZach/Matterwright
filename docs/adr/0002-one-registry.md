# 0002 · One operation registry

16 December 2026 · Status: Accepted

Independent operation lists can drift across scripts, help and saved recipes.

Declare a version, name, description, typed parameters, defaults, units, input and output kinds, and evaluator in one registry. Python, the compact language, recipe validation and both forms of the agent reference consume that declaration.

Check defaults at registration and recipe values at binding. Support finite floats, signed 64-bit integers, booleans, short text, XYZ triples, point arrays and face arrays. Integer parameters reject floating-point spellings. Text allows up to 256 UTF-8 bytes and excludes control characters.

The evaluator takes each resolved argument by name through a typed `Params` method such as `take_integer`. Moving arrays this way avoids copying them.

Require every declared input. Setting `Operation::repeat_last` allows the last kind to occur one or more times after any fixed inputs. Reject repetition without a last input. Show the flag in JSON and mark the repeating kind with `+` in compact signatures.

A new operation needs one registration and one implementation. A change in meaning requires a new version so old results cannot be mistaken for new ones.

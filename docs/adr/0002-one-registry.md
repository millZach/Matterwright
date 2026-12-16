# 0002 · One operation registry

16 December 2026 · Status: Accepted

Independent operation lists can drift across scripts, help and saved recipes.

Declare a version, name, description, typed parameters, defaults, units, input and output kinds, and evaluator in one registry. Python, the compact language, recipe validation and both forms of the agent reference consume that declaration.

A new operation needs one registration and one implementation. A change in meaning requires a new version so old results cannot be mistaken for new ones.

# Project vocabulary

Use the same terms for measured objects and imaginary ones.

| Term | Meaning in this project |
| --- | --- |
| Brief | What the user wants, including required features, behavior, appearance and any freedom left to the agent. |
| Reference | Optional evidence for an aspect of the brief. A dimensioned view can constrain geometry. A mood image can guide lighting. |
| Requirement | A condition the user or the intended use actually depends on. A medium, object type or default does not add requirements by itself. |
| Inference | An uncertain conclusion drawn from incomplete evidence, such as the shape of an unseen side. |
| Design choice | A detail the creator can choose within the brief. Keep it revisable and separate from measured facts. |
| Asset | An editable 3D creation. It can be continuous, multipart, abstract, organic, procedural or a combination. |
| Blockout | A low-cost first representation of the main shapes, volumes and relationships. |
| Rig | An optional set of controls and relationships that drives pose, deformation or motion. A rigid assembly may use only joints. |
| Revision | A reproducible state of the source, inputs and settings. A revision should identify what changed and what should remain intact. |
| Operation | A versioned declaration and the function that implements it, such as `translate`. |
| Recipe | An acyclic graph of operation calls with named outputs, such as a box followed by a translation. |
| Node | One validated call in a recipe, identified by its operation, version, parameters and input identities. |
| Scene | A recipe prepared by a session, with validated nodes, named parts and settings. The box scene uses millimeters. |
| Part | A named output of a scene. In the box recipe, `body` refers to the node `raised`. |
| Artifact | An immutable result that the core can store, reload and count against its cache budget, such as the mesh returned by `box`. |
| Store | The project folder's collection of objects, literals, recipes and revisions, each addressed by identity. |
| Session | A host's registry, store and object cache for one project folder, shared across edits. |
| Engine | Matterwright as a whole, including the core and its helpers. |
| Core | The Rust process that stays running. It manages the scene and named parts, stores operation history and revisions on disk, and loads geometry on demand. When an agent widens the ceramic bird’s wings, the core reuses the unchanged ring geometry. |
| Helper | A separate process that starts on demand and exits when its work is done, freeing its memory. Examples include Cycles for final renders and Blender for optional `.blend` export. |
| Verifier | The tool that measures relevant properties of a revision and prepares evidence for review. A check can pass, fail, be inapplicable or lack evidence. |
| Review sheet | A compact set of views that helps an agent or a person judge a particular revision. |
| Stage | A step in the build plan. For example, the Light stage adds the Cycles helper, materials and lights. Before moving on, test each stage on a measured assembly, a deforming organic form and an invention described only in words. |
| Held-out task | An independently defined brief kept unseen while a capability is designed. Its result tests whether that capability transfers. |

Separate judgments about **fidelity** to supplied material, **intent** in an open brief, **technical correctness** for the intended use and **appearance** under the intended lighting. Success on one does not establish success on the others.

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
| Revision | A saved state identified by its normalized recipe without source locations, named part IDs, recorded inputs, settings and optional parent. Comparing it with the parent identifies changed outputs. |
| Script | Text describing a recipe with calls and named outputs. |
| Chain | Calls connected by pipes. Each result supplies the next call’s first input. |
| Result label | Local name of a call that another input or part can reference, such as `raised`. |
| Source location | Position of a call for diagnostics during one request. A script supplies the operation token’s line and column. A JSON recipe can supply a `location` string. |
| Operation | A versioned declaration and the function that implements it, such as `translate`. |
| Recipe | An acyclic graph of operation calls with named outputs, such as a box followed by a translation. |
| Node | One validated call in a recipe, identified by its operation, version, parameters and input identities. |
| Scene | A recipe prepared by a session, with validated nodes, named parts and settings. The box scene uses millimeters. |
| Part | A named output of a scene. In the box recipe, `body` refers to the node `raised`. |
| Profile | Ordered planar contour used as a section or meridian, such as the outline for an extrusion. |
| Face group | Named set of polygon IDs whose descendants can retain membership through edits. One face can belong to several groups. |
| Edge use | One directed traversal of an edge by a face. |
| Boundary loop | Closed walk following the winding of single-use edges. |
| Shell | Faces connected through shared edges. A shell can be open or closed. |
| Source face | Polygon from which a triangle was derived. |
| Solid | Closed boundary oriented away from material. It can enclose cavities or contain separate regions. |
| Cutter | Solid subtracted from another solid. Its surfaces can form the walls of a cut. |
| Region boundary | Directed edges used once among selected faces, including open surface edges. |
| Vertex fan | Selected corners at a vertex connected through shared edges. |
| Rim | Faces between a region’s old boundary and its inset boundary. |
| Extrusion wall | Face bridging an old boundary edge to its displaced copy. |
| Control cage | Authored polygon mesh whose positions, faces and creases define a subdivision surface. |
| Crease | Sharpness weight assigned to an undirected edge to control subdivision across it. |
| Subdivision level | One refinement step that splits faces and computes new vertex positions. |
| Limit surface | Surface approached by continued subdivision, sampled at a requested resolution. |
| Artifact | An immutable result that the core can store, reload and count against its cache budget, such as the mesh returned by `box`. |
| Store | The project folder's collection of objects, measurements, literals, recipes and revisions, each addressed by identity. |
| Session | A host's registry, store and object cache for one project folder, shared across edits. |
| Engine | Shared request handler for one project, including the core and its helpers. |
| Core | Rust library that validates recipes, manages sessions, stores revisions and reuses unchanged artifacts. |
| Helper | Process that starts on demand and exits after one request. For example, `mw serve` sends a subdivision run to `mw request`. |
| Verifier | The tool that measures relevant properties of a revision and prepares evidence for review. A check can pass, fail, be inapplicable or lack evidence. |
| Check | Named measurement with a selector, target, units and required or advisory status. |
| Evidence | Value, scope and available witness points supporting a finding. Distinguish direct measurements from sampled estimates and missing evidence. |
| Surface distance | Smallest distance between the evaluated surfaces, even when one encloses the other. |
| Clearance | Surface distance for separate parts, or negative estimated depth when solid overlap is detected. Evidence is missing while containment is unresolved, as with open surfaces that share bounds. |
| Section | Open paths and closed loops where a plane cuts a surface. |
| Review sheet | A compact set of views that helps an agent or a person judge a particular revision. |
| Review camera | Saved pose, projection and aspect used to hold framing across revisions. |
| Review viewer | A page where a person turns a revision, compares it with an earlier one and leaves pins for the agent. It cannot change the model. |
| Review answer | A person's judgment of an earlier pin on a newer revision, either “fixed” or “still wrong”. The distance to the newer surface is separate evidence. |
| Pin | A person's note fixed to a surface point of a named part in one revision, with the view it was made from. For example, “seat the grip on the plug” on the grip's side face. |
| Viewport | Rectangular sample area of a panel, excluding labels, scale and axes. |
| Visible share | Fraction of viewport pixels that hit a named part. |
| Changed fraction | Fraction of matching rays whose nearest visible part or depth changes between revisions. |
| Exchange file | Portable representation of evaluated parts for another tool, with format-specific losses. |
| Source identity | BLAKE3 digest of the original imported bytes, retained in recipe inputs. |
| Rounding error | Greatest measured displacement of corresponding corners in an exchange file, expressed in scene units. |
| Reopen check | Comparison of decoded file contents with the expected parts, measurements and tolerances. |
| Stage | A step in the build plan. For example, the Light stage adds the Cycles helper, materials and lights. Before moving on, test each stage on a measured assembly, a deforming organic form and an invention described only in words. |
| Held-out task | An independently defined brief kept unseen while a capability is designed. Its result tests whether that capability transfers. |
| Trial | One assignment worked by one sitter in one language under one feedback condition, as a first delivery and a revision. |
| Sitter | The agent under test in a trial, identified by its model and effort. |
| Sitting | One fresh run of a sitter for one phase of a trial, with no memory of any earlier run. |
| Feedback condition | What a sitter may use to judge its own work in a trial: measurements alone, or measurements and a limited number of review sheets. |
| Breach | An action in a sitting that the trial protocol forbids. It makes the trial invalid. |

Separate judgments about **fidelity** to supplied material, **intent** in an open brief, **technical correctness** for the intended use and **appearance** under the intended lighting. Success on one does not establish success on the others.

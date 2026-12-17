# 0025 · People review and point, agents model

17 December 2026 · Status: Accepted · Amends [0001](0001-standalone-engine.md)

Decision 0001 said only agents would use Matterwright. The user now wants a person to work
beside the agent: to look at a model, point at what is wrong and have the agent see exactly
where. A spot described in words, or guessed by an agent from a screenshot, loses its
location.

People review through a light viewer. It shows a revision and lets a person turn it,
compare it with an earlier revision and pin a note to a point on its surface. The agent
receives each pin as the revision, the part, the surface point and normal in the engine's
frame and units, the view, the note and a picture. The viewer has no tool that changes
geometry. Every change still goes through the agent's interface, so the recipe, the
revision store and the checks remain the only source of a model.

The first version is a browser page with pins and a before and after switch. The user
chose it after trying a throwaway prototype (tag `prototype/review-viewer`, verdict on
[issue 40](https://github.com/millZach/Matterwright/issues/40)).

Low memory stays the primary goal. This project measured the prototype on one Windows
laptop in Edge, with models of at most 1,404 triangles: the page added about 60 MiB to an
already open browser, and about 140 MiB after a long session across three models. A fresh
browser with one empty tab used about 405 MiB by itself, so the viewer is light only where
a browser is already open. Idle headless Blender used 168 MiB in this project's benchmark.
Measure the page and whatever serves it with each change.

## Options considered

| Option | Why we ruled it out |
| --- | --- |
| Keep people out | The agent sends pictures and the person answers in words. The location of a problem is lost in both directions. |
| A modeling interface for people | Blender already is one. Its memory use and scope are what this project exists to avoid. |
| A native viewer application | More to build and install on each platform before the idea is proven. A browser is already on the person's laptop and phone. It remains possible later. |
| Drawing on a frozen view first | In the prototype one circle around a block listed three parts. A pin names one. Drawing can be added later. |

## Consequences

The engine needs a way to open a revision for review and a way to hand the pins to the
agent. A pin is evidence for the agent. It changes nothing by itself.

Later stages can show motion in the same viewer. Whether a person may ever move a rig point
there is undecided. Under this rule they can pin where it should go.

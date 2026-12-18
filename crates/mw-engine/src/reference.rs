use crate::protocol::request_index;
use mw_core::{Registry, Session};
use mw_geom::Mesh;

pub const USAGE: &str = "\
usage: mw ops [--json]
       mw reference
       mw run <script|recipe.json> [--parent <revision>] [--part <name>]... [--stats]
       mw show <revision>
       mw describe <revision> [--part <name>]... [--pair-budget <pairs>]
       mw check <revision> <checks.json> [--before <revision>]
       mw sheet <revision> --to <png> [--options <options.json>] [--before <revision>]
       mw review <revision> [--before <revision>] [--address <ip:port>] | mw review --stop
       mw pins <revision> [--wait <seconds>]
       mw compare <revision> --before <revision> [--region <region.json>] [--samples <count>]
       mw export <revision> --to <glb> [--meters-per-unit <scale>] [--smooth-angle <degrees>]
       mw import <file> [--format <glb|obj|stl|ply>] [--units <label>]
       mw request [<file>]
       mw serve
All except ops accept [--project <folder>].";

pub(crate) fn text(registry: &Registry<Mesh>) -> String {
    let mut text = mw_lang::reference(registry);
    let project = Session::<Mesh>::DEFAULT_PROJECT;
    let index = request_index();
    let options = serde_json::to_string(&mw_preview::Options::default()).unwrap();
    text.push_str(&format!(r#"
Commands
{USAGE}
Give run the file first. A literal .json suffix selects a recipe. Other files are scripts.
Paths resolve from the working directory. Use the same project (default {project}) across calls.
Write sheets and exports outside the project folder. Success replaces an existing output file.
A file matching an input recorded by the revision or before is kept. Choose another path.
Named commands print the result or diagnose on stderr. mw reference prints this text.

JSON requests
mw request reads a file or stdin. mw serve exchanges one object per line in order.
Send "request" and its fields together. ? means optional.
Valid JSON echoes id unchanged even with bad fields. Invalid JSON gets an error without id.
Read result if ok, else error.message.
{index}
Usually use script. Its JSON object form is recipe, e.g. {{"nodes":{{"x":{{"op":"box"}}}},"outputs":{{"p":"x"}}}}.
Use result.revision (64 hex digits) or a unique prefix of at least eight digits for revision, parent or before.
To record an edit, run the new script with parent set to the original revision. For compare, set
revision to the new ID and before to the original. All requests with before require matching unit labels.
parts is an array of names. stats is a boolean.
pair_budget caps exact tests on overlapping-box triangle pairs (plus broad-phase/ear work).
Measured on one laptop: ~1 s per million tested pairs; near-square sheets need ~9 per triangle, thin triangles more.
Use positive integer samples (compare defaults to 1024 per direction).
GLB export accepts m, mm, cm, km, in or ft. A positive meters_per_unit overrides any label.
Normals are flat unless smooth_angle_degrees is supplied (0 to 180 inclusive).
review address is ip:port (default 127.0.0.1 and a free port). stop takes no other field.
pins wait_seconds is 0 or more and returns early when a note or answer arrives.

Checks
Supply an array of objects with name, part, measure, target, units and required.
Set required to true for a requirement or false for an advisory. Even on success, each status
can be pass, fail, inapplicable or no_evidence. The target object has inclusive min and max or value
and nonnegative tolerance. Use the scene label for lengths, append ^2 for area or ^3 for volume,
use deg for angles and "" for counts and flags (0 or 1).
measure is an object with kind and any fields listed beside that kind below.
{MEASURES}
other names another part. group and other_group name face groups. direction is an XYZ triple.
plane has origin and normal triples. region selects a face group or an axis-aligned box.
{REGIONS}

Sheet options
All fields are optional. Omitted fields take these defaults.
{options}
size is [width,height] in pixels. threads is a positive cap. pass and focus are objects with kind.
Use lines, shaded, parts, groups (add part), depth or normal for pass. For focus use part (part),
group (part, group) or box (min, max). ghost shows surroundings. smooth and all_edges are booleans.
An empty cameras array fits four views. Reuse description.cameras or supply objects with name, eye, target,
up, optional aspect and projection. eye, target and up are XYZ triples. projection has kind
orthographic with height or perspective with vertical_fov_degrees.

Worked exchange
Send the run line, read its reply, then use the revision prefix in the check line.
{EXCHANGE}
"#));
    text
}

const MEASURES: &str = "\
vertex_count
edge_count
face_count group?
surface_area
volume
closed
shell_count
boundary_count
boundary_length
non_manifold_edges
winding_conflicts
zero_area_faces
unused_vertices
coincident_sets
self_intersection pair_budget
extent group? direction
directional_distance group? other other_group? direction
normal_angle group other other_group
distance other
clearance other
contact_area other tolerance
wall_thickness samples
section_area plane
section_perimeter plane
symmetry_maximum plane samples
symmetry_rms plane samples
change_maximum other region? samples
change_mean other region? samples";

const REGIONS: &str = r#"{"kind":"group","name":"x_max"}
{"kind":"box","min":[-1,-1,-1],"max":[1,1,1]}"#;

const EXCHANGE: &str = r#"{"request":"run","id":1,"script":"a=box\npart cube=a"}
{"id":1,"ok":true,"result":{"parts":{"cube":{"id":"e6399fc3a478d604b0db2e8d7d4d51f13469070949dc02a41d0b81676d6812d0","measurements":{"bounds":{"max":[0.5,0.5,0.5],"min":[-0.5,-0.5,-0.5]},"face_count":6,"surface_area":6.0,"vertex_count":8,"volume":1.0}}},"revision":"dbcb6120f81a6e5382daf31a95e19ab818029afcae98055852cb245de9513423","units":"m"}}
{"request":"check","id":2,"revision":"dbcb6120","checks":[{"name":"width","part":"cube","measure":{"kind":"extent","direction":[1,0,0]},"target":{"value":1,"tolerance":0.01},"units":"m","required":true}]}
{"id":2,"ok":true,"result":{"before":null,"checks":[{"evidence":{"accuracy":"exact","points":[[-0.5,-0.5,-0.5],[0.5,-0.5,-0.5]],"samples":null,"value":1.0},"measure":{"direction":[1.0,0.0,0.0],"group":null,"kind":"extent"},"name":"width","part":"cube","reason":null,"required":true,"status":"pass","target":{"tolerance":0.01,"value":1.0},"units":"m"}],"revision":"dbcb6120f81a6e5382daf31a95e19ab818029afcae98055852cb245de9513423"}}"#;

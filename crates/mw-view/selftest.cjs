// Exercise the exact inline script in CI without a browser or GPU.
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const assert = require("node:assert/strict");
const html = fs.readFileSync(path.join(__dirname, "src/viewer.html"), "utf8");
const script = html.split("<script>")[1].split("</script>")[0];
const {selftest, cast, covered, blockBounds, BLOCK, zoomAt} = vm.runInNewContext(
    script + "\n({selftest, cast, covered, blockBounds, BLOCK, zoomAt})", {TextEncoder, TextDecoder});

// A two-sided sheet at z=3. The ray from (2,3,7) reaches the sheet halfway
// to (2,3,-1). Put an unrelated block of triangles outside the ray first.
const sheet = {
    name:"sheet", origin:[1,2,3], metersPerUnit:.5,
    vertices:new Float32Array([0,0,0,0,1,0, 2,0,0,0,1,0, 0,0,-2,0,1,0, 5,0,0,0,1,0]),
    indices:new Uint32Array(BLOCK+3).fill(3)
};
sheet.indices.set([0,1,2],BLOCK);
sheet.bounds = blockBounds(sheet);
const eye = [2,3,7];
const spot = {number:1,revision:"a",part:"sheet",point:[2,3,3],normal:[0,0,1],camera:{eye}};
const shown = {revision:"a",meshes:[sheet]};
const after = (...meshes) => ({revision:"b",meshes});
assert.deepEqual([...cast([sheet],eye,[0,0,-1]).point],spot.point);
assert.equal(covered(shown,eye,spot),false);
assert.equal(covered(shown,[2,3,-1],spot),true);
assert.equal(covered(shown,[2,3,-1],{...spot,camera:{eye:[2,3,0]}}),false);
assert.equal(covered(after(sheet),eye,{...spot,point:[2,3,-1],part:"behind"}),true);
assert.equal(covered(after(sheet),eye,{...spot,point:[2,3,5]}),false);
assert.equal(covered(after(sheet),eye,{...spot,point:[12,3,-1]}),false);

// The old z=3 spot is under its own new surface at z=5. A different
// part at z=4 still blocks the spot, even behind that nearer surface.
const grown = {...sheet,origin:[1,2,5]};
const guard = {...sheet,name:"guard",origin:[1,2,4]};
const larger = after(grown);
assert.equal(covered(larger,eye,spot),false);
assert.equal(covered(after(grown,guard),eye,spot),true);
assert.equal(covered(larger,[2,3,-1],spot),true);
const moved = {...sheet,origin:[6,2,3]};
assert.equal(covered(after(moved),eye,spot),false);
assert.equal(covered(after(),eye,spot),false);
assert.equal(covered(after(),[2,3,-1],spot),true);
assert.equal(covered(after(moved,guard),eye,spot),true);
assert.equal(covered(after({...grown,name:"replacement"}),eye,spot),true);

// The saved ray at x=2 clears the opening. From x=6 it hits the near
// wall of the same part at (4,3,5), still on the original side of the face.
const hollow = {
    name:"sheet",origin:[1,2,3],metersPerUnit:.5,
    vertices:new Float32Array([...sheet.vertices, 1,1,0,0,1,0, 3,1,0,0,1,0, 1,1,-2,0,1,0]),
    indices:new Uint32Array([0,1,2,4,5,6])
};
for (const revision of ["a","b"]) {
    const model = {revision,meshes:[hollow]};
    assert.equal(covered(model,eye,spot),false);
    assert.equal(covered(model,[6,3,7],spot),true);
}
// A new part blocks the saved ray but clears the oblique ray. The inner
// wall is still on its original surface and must still self-occlude.
const screen = {...guard,origin:[0,1.5,4]};
assert.equal(covered(after(screen,hollow),[6,3,7],spot),true);

// A half-distance zoom moves the eye four units forward. A pinch can
// simultaneously move the midpoint, with parallax set by the picked depth.
const from = [.25,-.5];
const start = {from,distance:8,pan:[1,-2],depth:6};
const wheel = zoomAt(start,from,.5,2);
assert.equal(wheel.distance,4);
assert.deepEqual([...wheel.pan],[2,-4]);
assert.deepEqual([...zoomAt(start,[.5,0],.5,2).pan],[1.5,-5]);
assert.deepEqual([...zoomAt({...start,depth:8},[.5,0],.5,2).pan],[1,-6]);
const limit = zoomAt({...start,distance:32,depth:30},from,.01,25);
assert.equal(limit.distance,26.5);
assert.deepEqual([...limit.pan],[2.375,-4.75]);
console.log(selftest());

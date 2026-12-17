// Exercise the exact inline script in CI without a browser or GPU.
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const assert = require("node:assert/strict");
const html = fs.readFileSync(path.join(__dirname, "src/viewer.html"), "utf8");
const script = html.split("<script>")[1].split("</script>")[0];
const {selftest, cast, covered, onSurface, spotTolerance, blockBounds, BLOCK, zoomAt} = vm.runInNewContext(
    script + "\n({selftest, cast, covered, onSurface, spotTolerance, blockBounds, BLOCK, zoomAt})", {TextEncoder, TextDecoder});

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
// The saved face points away even if another part wins a tie at the spot,
// or roundoff puts the ray just outside the edge x + y = 7.
const shared = {...shown,meshes:[{...sheet,name:"overlay"},sheet]};
assert.equal(covered(shared,[2,3,-1],spot),true);
const edge = {...spot,point:[3,4,3],camera:{eye:[3,4,7]}};
assert.equal(covered(shown,[0,5,0],edge),true);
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

// Extend the same part's near wall across x=2. The original face at z=3
// still exists, even though the saved view now hits z=5 first.
const closed = after({...hollow,vertices:new Float32Array([
    ...sheet.vertices, 0,1,0,0,1,0, 3,1,0,0,1,0, 0,1,-3,0,1,0
])});
assert.equal(onSurface(closed,spot),true);
assert.equal(covered(closed,eye,spot),true);

// Local scene triangle (0,0,0), (1,0,0), (0,1,1), stored in GLB axes.
const z = 1e10, front = [.2,-.7,z+2.3];
const distant = {
    name:"sheet",origin:[0,0,z],metersPerUnit:1,
    vertices:new Float32Array([0,0,0,0,1,1, 1,0,0,0,1,1, 0,1,-1,0,1,1]),
    indices:new Uint32Array([0,1,2])
};
const farPin = {...spot,...cast([distant],[.2,.3,z+3],[0,0,-1]),camera:{eye:front}};
assert.deepEqual([...farPin.point],[.2,.3,z+.3]);
assert.equal(covered({...shown,meshes:[distant]},front,farPin),false);
assert.equal(onSurface(after(distant),farPin),true);

// Contact includes edges and corners, independently of the saved view.
const flat = {
    name:"sheet",origin:[0,0,1e6],metersPerUnit:1,
    vertices:new Float32Array([0,0,0,0,1,0, 1,0,0,0,1,0, 0,0,-1,0,1,0]),
    indices:new Uint32Array([0,1,2])
};
const low = {...spot,point:[.2,.3,1e6],camera:{eye:[-.8,.3,1e6+.01]}};
const grazing = [.2,-9.7,z-9.5];
assert.equal(onSurface(after(flat),low),true);
assert.equal(onSurface(after(distant),{...farPin,camera:{eye:grazing}}),true);
const boundary = {...farPin,point:[.5,.5,z+.5],camera:{eye:[.5,-.5,z+2.5]}};
assert.equal(onSurface(after(distant),boundary),true);
assert.equal(onSurface(after(distant),{...boundary,point:[.5-1e-7,.5,z+.5]}),true);
const tolerance = spotTolerance(low.point,low.point.map((x,i)=>x-low.camera.eye[i]));
const touches = (point,part=flat) => onSurface(after(part),{...low,point});
assert.equal(touches([.2,.3,1e6+100*tolerance]),false);
assert.equal(touches([-100*tolerance,.3,1e6]),false);
assert.equal(touches([0,0,1e6]),true);
assert.equal(touches([-.5*tolerance,.3,1e6]),true);
assert.equal(touches([-.8*tolerance,-.8*tolerance,1e6]),false);
assert.equal(touches([.2,0,1e6],{...flat,indices:new Uint32Array([0,1,1])}),false);

// At a shallow angle a tiny error across the face can look large along the ray.
assert.equal(covered({...shown,meshes:[distant]},grazing,farPin),false);
// A small upright triangle cuts that ray at y=.29, just before the pin at y=.3.
const blocker = {...distant,name:"blocker",vertices:new Float32Array([
    .19,.28,-.29,0,0,1, .21,.28,-.29,0,0,1, .2,.30,-.29,0,0,1
])};
assert.equal(covered({...shown,meshes:[distant,blocker]},grazing,farPin),true);
// The shading normals point nearly along the ray. The face itself has not moved.
const smooth = {...distant,vertices:distant.vertices.slice()};
for (const i of [3,9,15]) smooth.vertices.set([0,1,-.75],i);
const smoothPin = {...farPin,...cast([smooth],[.2,.3,z+3],[0,0,-1]),camera:{eye:grazing}};
assert.equal(covered({...shown,meshes:[smooth]},grazing,smoothPin),false);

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

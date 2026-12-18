// Exercise the exact inline script in CI without a browser or GPU.
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const assert = require("node:assert/strict");
const html = fs.readFileSync(path.join(__dirname, "src/viewer.html"), "utf8");
const script = html.split("<script>")[1].split("</script>")[0];
const {selftest, cast, covered, onSurface, spotTolerance, blockBounds, BLOCK, zoomAt, orbitCamera, depthRanges, nearbyBlocks, visibleSide} = vm.runInNewContext(
    script + "\n({selftest, cast, covered, onSurface, spotTolerance, blockBounds, BLOCK, zoomAt, orbitCamera, depthRanges, nearbyBlocks, visibleSide})", {TextEncoder, TextDecoder});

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
assert.deepEqual([...smoothPin.normal],[-0,-1/Math.sqrt(2),1/Math.sqrt(2)]);
assert.equal(covered({...shown,meshes:[smooth]},grazing,smoothPin),false);

// The surface is eight units ahead of the eye, two units nearer than
// the middle. The same wheel step must halve the surface distance twice.
const from = [.25,-.5], pivot = [3,5,7];
const start = {from,pivot,distance:8,pan:[-2,4],centerDepth:10,surface:true};
const wheel = zoomAt(start,from,.5,2);
assert.equal(wheel.distance,4);
assert.deepEqual([...wheel.pan],[-1,2]);
const closer = zoomAt({...start,...wheel,centerDepth:6},from,.5,2);
assert.equal(closer.distance,2);
assert.deepEqual([...closer.pan],[-.5,1]);
assert.deepEqual([...zoomAt(start,[.5,0],.5,2).pan],[-2,0]);
const limit = zoomAt(start,from,0,2);
assert.equal(limit.distance,1/128);
assert.deepEqual([...limit.pan],[-1/512,1/256]);
const stopped = zoomAt({...start,...limit,centerDepth:2+1/128},from,.5,2);
assert.equal(stopped.distance,limit.distance);
assert.deepEqual([...stopped.pan],[...limit.pan]);
assert.equal(zoomAt(start,from,Infinity,2).distance,198);
const empty = {...start,surface:false,distance:32,centerDepth:32,pan:[1,-2]};
const guardZoom = zoomAt(empty,from,.01,25);
assert.equal(guardZoom.distance,26.5);
assert.deepEqual([...guardZoom.pan],[2.375,-4.75]);
assert.equal(zoomAt({...empty,centerDepth:-1},from,.5,25).distance,32);

// A quarter turn and a tilt keep the pivot at the same screen offsets.
assert.deepEqual([...orbitCamera(wheel,0,0).eye],[2,1,9]);
const turned = orbitCamera(wheel,Math.PI/2,0);
assert.ok(turned.eye.every((x,i)=>Math.abs(x-[7,4,9][i])<1e-14));
for (const c of [turned,orbitCamera(wheel,1,.4)]) {
    const along = axis => axis.reduce((sum,v,i)=>sum+v*(pivot[i]-c.eye[i]),0);
    assert.ok(Math.abs(along(c.right)-1)<1e-14);
    assert.ok(Math.abs(along(c.up)+2)<1e-14);
    assert.ok(Math.abs(along(c.back)+4)<1e-14);
}
// A tetrahedron in GLB axes. An eye inside sees the opposite side, and
// reversing winding changes which faces can safely be skipped.
const tetra = {
    name:"tetra", singleShell:true, origin:[0,0,0], metersPerUnit:1,
    vertices:new Float32Array([0,0,0,0,0,1, 1,0,0,0,0,1, 0,1,0,0,0,1, 0,0,1,0,0,1]),
    indices:new Uint32Array([0,2,1,0,1,3,0,3,2,1,2,3])
};
const reversed = {...tetra,indices:tetra.indices.slice().reverse()};
for (const [point,side] of [[[.2,1,.2],1],[[.2,-2,.2],1],[[.1,-.1,.1],-1]]) {
    assert.equal(visibleSide(tetra,point),side);
    assert.equal(visibleSide(reversed,point),-side);
    assert.equal(visibleSide(sheet,point),0);
}

// Window depth is linear in reciprocal distance within each slice.
function stored({near,far},d,bits) {
    return Math.round((1/near-1/d)/(1/near-1/far)*(2**bits-1));
}
for (const bits of [24,16]) {
    const fit = depthRanges(3,bits), mid = depthRanges(.1,bits), stop = depthRanges(1/256,bits);
    assert.equal(fit.length,1);
    assert.deepEqual({...fit[0]},{near:1.99,far:4.01});
    assert.deepEqual({...depthRanges(100,bits)[0]},{near:98.99,far:101.01});
    assert.equal(depthRanges(-2,bits).length,0);
    assert.deepEqual(Array.from(stop,r=>r.near),bits===24
        ? [1/32,1/2048,2**-17,2**-23]
        : [1/8,1/128,1/2048,2**-15,2**-19,2**-23]);
    // Sweep the sphere past the eye. There must be no gaps, including when
    // a sphere bound falls on a slice boundary or lies behind the eye.
    for (const center of [3,1.12,1.01+1/32,1.02,.1,1/256,0,-.99]) {
        const ranges = depthRanges(center,bits);
        assert.equal(ranges[0].far,center+1.01);
        assert.equal(ranges.at(-1).near,Math.max(center-1.01,2**-23));
        for (const [i,range] of ranges.entries()) {
            const {near,far} = range;
            if (i) assert.equal(far,ranges[i-1].near*1.01);
            assert.ok(near<far && far/near<=(bits===24?66:18));
            assert.equal(stored(range,near,bits),0);
            assert.equal(stored(range,far,bits),2**bits-1);
            for (let j=1;j<=128;j++) {
                const d = near*(far/near)**(j/128);
                if (bits===24) assert.ok(stored(range,d,bits)>stored(range,d/1.00001,bits));
            }
        }
    }
    const samples = [[fit,3],[mid,.1],[stop,1/256]].flatMap(([ranges,d]) =>
        [d,d+1].map(z=>stored(ranges.findLast(r=>r.near<=z && z<=r.far),z,bits)));
    assert.deepEqual(samples,bits===24
        ? [11212772,16735895,11868470,16772797,14910737,16771900]
        : [43799,65374,64400,65459,61126,65443]);
}
// Tangency, adjacent blocks, a gap and a short final block. Keep draw offsets
// in index units even when the first submitted block is not the first one.
const boxes = new Float32Array([9,0,0,10,1,1, 3,4,0,6,7,1, -1,-1,-1,1,1,1,
    -9,-9,-9,-6,-6,-6, 0,-2,-3,1,0,-1]);
const draws = [];
nearbyBlocks(boxes,4*BLOCK+3,[0,0,0],5,(start,count)=>draws.push([start,count]));
assert.deepEqual(draws,[[BLOCK,2*BLOCK],[4*BLOCK,3]]);
console.log(selftest());

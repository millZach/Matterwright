import * as T from 'three';
import { GLTFLoader } from 'gltf';
import { OrbitControls } from 'orbit';

const $ = id => document.getElementById(id);
const styles = { A: 'Pins', B: 'Mark-up', C: 'Side by side' };
const subjects = { gauge: 'Plug gauge', bud: 'Leaning bud', echo: 'Echo trap' };
const params = new URLSearchParams(location.search);
const testing = params.get('selftest') === '1';
const systemDark = matchMedia('(prefers-color-scheme: dark)');
const mobile = matchMedia('(max-width: 900px)');
const vec = xyz => new T.Vector3(...xyz);
const stage = $('stage'), view = $('view'), ink = $('ink'), editor = $('editor');
const records = new Map();
let style = params.get('variant')?.toUpperCase();
if (!Object.hasOwn(styles, style)) style = 'A';
let subject = 'gauge', version = 1, open = false, selected = null, draft = null;
let renderer, controls, root, hover, frame, tap, flight, check, fitDistance;
const scene = new T.Scene();
const camera = new T.PerspectiveCamera(32);
camera.up.set(0, 0, 1);
const loader = new GLTFLoader();
const ray = new T.Raycaster();
const parts = new Map();

function current() {
  return models[subject][version - 1];
}

function notes() {
  const key = style + subject;
  if (!records.has(key)) records.set(key, []);
  return records.get(key);
}

function size(name) {
  const { min, max } = current().parts[name].measurements.bounds;
  return max.map((v, i) => v - min[i]);
}

const number = v => String(+v.toFixed(3));
const dimensions = values => values.map(number).join(' × ') + ' ' + current().units;
const escape = text => text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;');
const icon = id => `<svg aria-hidden="true"><use href="#${id}"/></svg>`;

function setupScene() {
  renderer = new T.WebGLRenderer({ canvas: view, antialias: true });
  controls = new OrbitControls(camera, view);
  controls.addEventListener('change', invalidate);
  controls.addEventListener('start', () => { flight = null; highlight(null); });
  const sky = new T.HemisphereLight(0xffffff, 0xb6c4df, 1.32);
  sky.position.set(0, 0, 1);
  scene.add(sky);
  for (const [x, y, z, energy] of [[-4,-5,7,2.25], [3,4,3,1.1]]) {
    const light = new T.DirectionalLight(0xffffff, energy);
    light.position.set(x, y, z);
    scene.add(light);
  }
  systemDark.addEventListener('change', invalidate);
  new ResizeObserver(resize).observe(stage);
}

async function loadModel(reset) {
  stopEditing();
  flight = tap = null;
  highlight(null);
  const { glb, units, parts: expected } = current();
  const bytes = Uint8Array.from(atob(glb), c => c.charCodeAt(0));
  const asset = await loader.parseAsync(bytes.buffer, '');
  if (root) {
    scene.remove(root);
    root.traverse(o => {
      if (o.isMesh) {
        o.geometry.dispose();
        o.material.dispose();
      }
    });
    parts.clear();
  }
  root = asset.scene;
  // Put the scene itself in the engine frame. All rays, cameras and pins use it.
  root.rotation.x = Math.PI / 2;
  root.scale.setScalar({ mm: 1000, cm: 100, m: 1 }[units]);
  scene.add(root);
  root.updateMatrixWorld(true);
  const colors = {
    frame: 0xa2b4c9, plug: 0x546b88, grip: 0x34496a,
    petals: 0x90a8ca, stem: 0x475e78, membrane: 0x99b3cf, echo: 0x40567c,
  };
  const warnings = new Set(Object.keys(expected));
  for (const part of root.children) {
    const name = part.name;
    parts.set(name, part);
    part.traverse(o => {
      if (!o.isMesh) return;
      o.userData.part = name;
      o.material.dispose();
      o.material = new T.MeshStandardMaterial({
        color: colors[name], side: T.DoubleSide, roughness: .65, metalness: .06,
      });
    });
    // precise=true visits the actual vertices, including every face group.
    const bounds = new T.Box3().setFromObject(part, true);
    const source = expected[name]?.measurements.bounds;
    const close = side => bounds[side].distanceTo(vec(source[side])) < 1e-5;
    if (source && close('min') && close('max')) warnings.delete(name);
    else warnings.add(name);
  }
  check = [...warnings];
  update();
  resize();
  if (reset) home();
  draw();
}

// Fit both versions together. Stepping between them never recenters a change.
function framing() {
  const box = new T.Box3(), corners = [];
  for (const model of models[subject]) {
    for (const { measurements: { bounds: { min, max } } } of Object.values(model.parts)) {
      for (const x of [min[0], max[0]]) for (const y of [min[1], max[1]]) {
        for (const z of [min[2], max[2]]) {
          const p = new T.Vector3(x, y, z);
          box.expandByPoint(p);
          corners.push(p);
        }
      }
    }
  }
  const center = box.getCenter(new T.Vector3());
  const eye = vec({ gauge: [.56,-1,.34], bud: [.37,-1,.27], echo: [.52,-1,.45] }[subject]).normalize();
  const right = camera.up.clone().cross(eye).normalize();
  const vertical = eye.clone().cross(right);
  const slope = Math.tan(T.MathUtils.degToRad(camera.fov / 2));
  const distance = Math.max(...corners.map(p => {
    p.sub(center);
    return p.dot(eye) + Math.max(
      Math.abs(p.dot(right)) / (camera.aspect * .81),
      Math.abs(p.dot(vertical)) / (style === 'B' ? (stage.clientHeight < 500 ? .57 : .64) : .7)
    ) / slope;
  }));
  return { center, eye, distance };
}

function home() {
  flight = null;
  const { center, eye, distance } = framing();
  fitDistance = distance;
  camera.position.copy(center).addScaledVector(eye, distance);
  controls.target.copy(center);
  controls.minDistance = distance / 30;
  controls.maxDistance = distance * 10;
  camera.near = distance / 1000;
  camera.far = distance * 20;
  camera.updateProjectionMatrix();
  controls.update();
  invalidate();
}

function resize() {
  if (!root) return;
  const { clientWidth: w, clientHeight: h } = stage;
  if (!w || !h) return;
  if (draft?.drawing) {
    fitPaper();
    return;
  }
  renderer.setPixelRatio(Math.min(2, devicePixelRatio));
  renderer.setSize(w, h, false);
  camera.aspect = w / h;
  camera.updateProjectionMatrix();
  const { distance } = framing();
  if (fitDistance) {
    camera.position.sub(controls.target).multiplyScalar(distance / fitDistance).add(controls.target);
  }
  fitDistance = distance;
  controls.update();
  invalidate();
}

function rememberView() {
  return {
    position: camera.position.toArray(), target: controls.target.toArray(), up: camera.up.toArray(),
    verticalFovDegrees: camera.fov, imageSize: [view.width, view.height],
  };
}

function recall(item) {
  if (draft) return;
  selected = item;
  update();
  const from = rememberView(), to = item.camera;
  const start = performance.now(), duration = matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : 340;
  const token = flight = {};
  const offset = pose => vec(pose.position).sub(vec(pose.target));
  const a = offset(from), b = offset(to);
  const rotation = new T.Quaternion().setFromUnitVectors(a.clone().normalize(), b.clone().normalize());
  function step(now) {
    if (flight !== token) return;
    const t = duration ? Math.min(1, (now - start) / duration) : 1;
    const mix = t * t * (3 - 2 * t);
    controls.target.lerpVectors(vec(from.target), vec(to.target), mix);
    camera.position.copy(a).applyQuaternion(new T.Quaternion().slerp(rotation, mix))
      .setLength(T.MathUtils.lerp(a.length(), b.length(), mix)).add(controls.target);
    controls.update();
    if (t < 1) requestAnimationFrame(step);
    else flight = null;
  }
  step(start);
}

function invalidate() {
  if (!frame) frame = requestAnimationFrame(() => { frame = null; draw(); });
}

function draw() {
  if (!root || draft?.drawing) return;
  renderer.setClearColor(systemDark.matches ? 0x111720 : 0xf2f5f9);
  renderer.render(scene, camera);
  const pins = $('pins');
  pins.replaceChildren();
  const list = draft ? [...notes(), draft] : notes();
  for (const item of list) {
    if (style === 'C' && item !== (draft || selected)) continue;
    const p = vec(item.spots[0].point);
    const projected = p.clone().project(camera);
    if (Math.abs(projected.z) > 1) continue;
    const x = (1 + projected.x) * view.clientWidth / 2;
    const y = (1 - projected.y) * view.clientHeight / 2;
    const pin = document.createElement('span');
    pin.textContent = item.id;
    pin.className = 'pin';
    pin.classList.toggle('selected', item === (draft || selected));
    const hit = pick(projected.x, projected.y);
    pin.classList.toggle('behind', !!hit && hit.distance < camera.position.distanceTo(p) - 1e-5);
    pin.style.left = x + 'px';
    pin.style.top = y + 'px';
    pins.append(pin);
    if (item === draft && style === 'A') positionEditor(x, y);
  }
}

function pick(x, y) {
  ray.setFromCamera({ x, y }, camera);
  return ray.intersectObject(root, true)[0];
}

function spot(hit) {
  const part = hit.object.userData.part;
  const normal = hit.face.normal.clone().transformDirection(hit.object.matrixWorld);
  return { part, size: size(part), point: hit.point.toArray(), normal: normal.toArray() };
}

function compareSpot({ part, point, normal }) {
  if (!parts.has(part)) return { status: 'This part is gone' };
  const p = vec(point), n = vec(normal);
  let nearest = Infinity;
  // Start just behind the point on each pass so a coincident face isn't missed.
  for (const sign of [1, -1]) {
    ray.set(p.clone().addScaledVector(n, -sign * 1e-5), n.clone().multiplyScalar(sign));
    for (const hit of ray.intersectObject(parts.get(part), true)) {
      const distance = hit.point.sub(p).dot(n);
      if (Math.abs(distance) < Math.abs(nearest)) nearest = distance;
    }
  }
  if (!Number.isFinite(nearest)) return { status: 'Part still exists, but no surface crosses this spot' };
  if (Math.abs(nearest) < 1e-5) return { status: 'Unchanged here', signedDistance: 0 };
  const distance = Math.abs(nearest) < .001 ? 'less than 0.001' : number(Math.abs(nearest));
  return { status: `The surface here moved ${distance} ${current().units}`, signedDistance: nearest };
}

function highlight(name) {
  if (hover === name) return;
  for (const part of [hover, name]) {
    parts.get(part)?.traverse(o => {
      if (o.isMesh) o.material.emissive.set(part === name ? 0x234f98 : 0);
    });
  }
  hover = name;
  $('inspect').hidden = !name;
  if (name) $('inspect').textContent = name + ' · ' + dimensions(size(name));
  invalidate();
}

function atPointer(e) {
  const rect = view.getBoundingClientRect();
  return pick(2 * (e.clientX - rect.left) / rect.width - 1, 1 - 2 * (e.clientY - rect.top) / rect.height);
}

function moved(e) {
  return tap && (tap.id !== e.pointerId || Math.hypot(e.clientX - tap.x, e.clientY - tap.y) > 5);
}

view.onpointerdown = e => {
  tap = !draft && e.isPrimary && !e.button && !e.ctrlKey && !e.shiftKey && !e.metaKey
    ? { id: e.pointerId, x: e.clientX, y: e.clientY } : null;
};
view.onpointermove = e => {
  if (moved(e)) tap = null;
  if (!e.buttons && e.pointerType === 'mouse' && !draft) highlight(atPointer(e)?.object.userData.part);
};
view.onpointerleave = () => highlight(null);
view.onpointercancel = () => { tap = null; };
view.onpointerup = e => {
  const click = tap && !moved(e);
  tap = null;
  if (!click || !root) return;
  const hit = atPointer(e);
  if (!hit) return highlight(null);
  if (style === 'B') return highlight(hit.object.userData.part);
  startPin(spot(hit));
};

function startRecord() {
  flight = null;
  controls.enabled = false;
  highlight(null);
  draw();
  return {
    id: notes().length + 1, subject: subjects[subject], version, revision: current().revision,
    units: current().units, camera: rememberView(), spots: [], note: '',
  };
}

function picture(canvas, crop) {
  const image = document.createElement('canvas');
  const [x, y, w, h] = crop;
  const scale = Math.min(1, 640 / Math.max(w, h));
  image.width = Math.round(w * scale);
  image.height = Math.round(h * scale);
  const ctx = image.getContext('2d');
  ctx.fillStyle = getComputedStyle(document.querySelector('main')).backgroundColor;
  ctx.fillRect(0, 0, image.width, image.height);
  ctx.drawImage(canvas, x, y, w, h, 0, 0, image.width, image.height);
  if (canvas === view) {
    ctx.beginPath();
    ctx.arc(image.width / 2, image.height / 2, image.width / 34, 0, 2 * Math.PI);
    ctx.fillStyle = '#2356dc';
    ctx.fill();
    ctx.lineWidth = image.width / 100;
    ctx.strokeStyle = '#fff';
    ctx.stroke();
  }
  const data = image.toDataURL('image/jpeg', .87);
  return {
    sizeKB: +(atob(data.split(',')[1]).length / 1000).toFixed(1),
    imageSize: [image.width, image.height], crop, data,
  };
}

function startPin(point) {
  const record = startRecord();
  record.spots.push(point);
  const p = vec(point.point).project(camera);
  const x = (1 + p.x) * view.width / 2, y = (1 - p.y) * view.height / 2;
  const w = Math.min(view.width * .93, view.height);
  // A crop may extend past the edge. Keep the mark on the exact center.
  record.picture = picture(view, [x - w / 2, y - w * .3, w, w * .6]);
  draft = record;
  update();
  draw();
  $('note').focus({ preventScroll: true });
}

function positionEditor(x, y) {
  const w = editor.offsetWidth, h = editor.offsetHeight;
  const gap = 24;
  let left = x + w + gap < stage.clientWidth ? x + gap : x - w - gap;
  let top = y - h / 2;
  if (left < 0) {
    left = x - w / 2;
    top = y > h + gap && y < stage.clientHeight / 2 ? y - gap - h : y + gap;
    if (top + h > stage.clientHeight) top = y - gap - h;
  }
  editor.style.left = Math.max(8, Math.min(left, stage.clientWidth - w - 8)) + 'px';
  editor.style.top = Math.max(8, Math.min(top, stage.clientHeight - h - 8)) + 'px';
}

function stopEditing() {
  draft = null;
  controls.enabled = true;
  editor.hidden = true;
  editor.removeAttribute('style');
  $('note').value = '';
  ink.hidden = true;
  ink.width = ink.height = 0;
  view.style.visibility = '';
}

function cancel() {
  stopEditing();
  update();
  resize();
}

function startDrawing() {
  draft = startRecord();
  const paper = document.createElement('canvas');
  const scale = Math.min(1, 1440 / Math.max(view.width, view.height));
  paper.width = ink.width = Math.round(view.width * scale);
  paper.height = ink.height = Math.round(view.height * scale);
  paper.getContext('2d').drawImage(view, 0, 0, ink.width, ink.height);
  draft.drawing = { paper, strokes: [], tool: 'circle' };
  ink.hidden = false;
  view.style.visibility = 'hidden';
  open = false;
  update();
  fitPaper();
  paint();
}

function fitPaper() {
  const top = $('tools').offsetHeight + (mobile.matches ? 12 : 24);
  const height = Math.max(1, editor.offsetTop - top - 6);
  const scale = Math.min(stage.clientWidth / ink.width, height / ink.height);
  Object.assign(ink.style, {
    left: (stage.clientWidth - scale * ink.width) / 2 + 'px',
    top: top + (height - scale * ink.height) / 2 + 'px',
    width: scale * ink.width + 'px', height: scale * ink.height + 'px',
  });
}

function paths({ tool, points }) {
  const [x, y] = points[0], [u, v] = points.at(-1);
  if (tool === 'scribble') return [points];
  if (tool === 'circle') {
    return [Array.from({ length: 73 }, (_, i) => {
      const angle = i * Math.PI / 36;
      return [(u+x + (u-x)*Math.cos(angle))/2, (v+y + (v-y)*Math.sin(angle))/2];
    })];
  }
  const angle = Math.atan2(v-y, u-x);
  const length = Math.min(ink.width * .055, Math.hypot(v-y, u-x) * .35);
  const barb = a => [u-length*Math.cos(a), v-length*Math.sin(a)];
  return [[[u,v],[x,y]], [barb(angle-.52), [u,v], barb(angle+.52)]];
}

function paint() {
  const { paper, strokes } = draft.drawing;
  const ctx = ink.getContext('2d');
  ctx.drawImage(paper, 0, 0);
  ctx.lineCap = ctx.lineJoin = 'round';
  for (const stroke of strokes) {
    ctx.beginPath();
    for (const [start, ...rest] of paths(stroke)) {
      ctx.moveTo(...start);
      for (const p of rest) ctx.lineTo(...p);
    }
    for (const [color, width] of [['#ffffff', 6], ['#2356dc', 3.5]]) {
      ctx.strokeStyle = color;
      ctx.lineWidth = width * ink.width / Math.max(ink.clientWidth, 1);
      ctx.stroke();
    }
  }
  $('undo').disabled = !strokes.length;
}

function sampleDrawing() {
  const spots = [];
  let arrowTip = -1;
  for (const [stroke, shape] of draft.drawing.strokes.entries()) {
    const first = spots.length;
    for (const line of paths(shape)) {
      // Walk the drawn line, including long segments from a fast finger.
      let previous;
      const sample = (x, y) => {
        if (previous && Math.hypot(x-previous[0], y-previous[1]) < 7) return;
        previous = [x, y];
        const hit = pick(2*x/ink.width - 1, 1 - 2*y/ink.height);
        if (hit) spots.push({ ...spot(hit), stroke: stroke + 1 });
      };
      sample(...line[0]);
      for (let i = 1; i < line.length; i++) {
        const [x, y] = line[i-1], [u, v] = line[i];
        const steps = Math.ceil(Math.hypot(u-x, v-y) / 8);
        for (let j = 1; j <= steps; j++) sample(x + (u-x)*j/steps, y + (v-y)*j/steps);
      }
    }
    if (shape.tool === 'arrow' && spots.length > first) arrowTip = first;
  }
  // Show the latest pointing gesture first. Keep every other hit in the record.
  if (arrowTip > 0) spots.unshift(...spots.splice(arrowTip, 1));
  draft.spots = spots;
  updateEditor();
  fitPaper();
}

function inkPoint(e) {
  const rect = ink.getBoundingClientRect();
  return [
    T.MathUtils.clamp((e.clientX-rect.left)/rect.width, 0, 1) * ink.width,
    T.MathUtils.clamp((e.clientY-rect.top)/rect.height, 0, 1) * ink.height,
  ];
}

ink.onpointerdown = e => {
  if (!e.isPrimary || e.button) return;
  ink.setPointerCapture(e.pointerId);
  const { tool, strokes } = draft.drawing;
  strokes.push({ tool, points: [inkPoint(e)] });
};
ink.onpointermove = e => {
  if (!e.isPrimary || !draft?.drawing || !ink.hasPointerCapture(e.pointerId)) return;
  const stroke = draft.drawing.strokes.at(-1);
  if (!stroke) return;
  if (stroke.tool !== 'scribble') stroke.points.length = 1;
  stroke.points.push(inkPoint(e));
  paint();
};
ink.onpointerup = e => {
  if (!e.isPrimary || !draft?.drawing || !ink.hasPointerCapture(e.pointerId)) return;
  ink.onpointermove(e);
  const { strokes } = draft.drawing;
  const [start, ...points] = strokes.at(-1).points;
  if (points.every(([x,y]) => Math.hypot(x-start[0], y-start[1]) < 3)) strokes.pop();
  paint();
  sampleDrawing();
};
ink.onpointercancel = e => {
  if (e.isPrimary && draft?.drawing) {
    draft.drawing.strokes.pop();
    paint();
    sampleDrawing();
  }
};
// A touch just after a stroke can lose its compatibility click.
for (const button of $('tools').querySelectorAll('button')) {
  button.addEventListener('pointerup', e => {
    if (e.pointerType === 'touch' && e.isPrimary && button.contains(document.elementFromPoint(e.clientX, e.clientY))) {
      button.click();
    }
  });
  button.addEventListener('click', e => {
    if (e.pointerType === 'touch') e.stopImmediatePropagation();
  }, true);
}
$('undo').onclick = () => {
  draft.drawing.strokes.pop();
  paint();
  sampleDrawing();
};
for (const button of document.querySelectorAll('[data-tool]')) {
  button.onclick = () => {
    draft.drawing.tool = button.dataset.tool;
    updateEditor();
  };
}

function partNames(item) {
  return [...new Set(item.spots.map(p => p.part))].join(', ');
}

function updateEditor() {
  if (!draft) return;
  const point = draft.spots[0];
  if (draft.drawing) {
    for (const button of document.querySelectorAll('[data-tool]')) {
      button.setAttribute('aria-pressed', button.dataset.tool === draft.drawing.tool);
    }
    const { strokes, tool } = draft.drawing;
    $('noteLabel').textContent = point ? 'On ' + partNames(draft) + ' · ' + draft.spots.length + ' spots'
      : strokes.length ? 'The drawing missed the model. Draw on a part.'
      : tool === 'circle' ? 'Drag across a part to circle it.' : 'Draw on the picture.';
  } else {
    $('noteLabel').textContent = `Spot ${draft.id} · ${point.part} · ${dimensions(point.size)}`;
  }
  $('submit').textContent = style === 'C' ? 'Send note' : 'Add note';
  $('submit').disabled = !point || !$('note').value.trim();
}

async function saveNote() {
  const item = draft;
  if (!item.spots.length) return;
  item.note = $('note').value.trim();
  if (item.drawing) {
    // Include every stroke with some room for the surrounding parts.
    const area = new T.Box2();
    for (const stroke of item.drawing.strokes) {
      for (const line of paths(stroke)) for (const xy of line) area.expandByPoint(new T.Vector2(...xy));
    }
    const pad = .18 * Math.min(ink.width, ink.height);
    const width = Math.min(ink.width, Math.max(area.max.x-area.min.x + 2*pad, pad*4));
    const height = Math.min(ink.height, Math.max(area.max.y-area.min.y + 2*pad, width*.58));
    const cx = T.MathUtils.clamp((area.min.x+area.max.x-width)/2, 0, ink.width-width);
    const cy = T.MathUtils.clamp((area.min.y+area.max.y-height)/2, 0, ink.height-height);
    item.picture = picture(ink, [cx, cy, width, height]);
    item.picture.crop = item.picture.crop.map((v, i) => v * item.camera.imageSize[i%2] / (i%2 ? ink.height : ink.width));
    delete item.drawing;
  }
  selected = item;
  notes().push(item);
  open = true;
  stopEditing();
  if (style === 'C' && version === 1) await stepTo(2);
  else {
    update();
    resize();
  }
  $('records').scrollTop = 0;
}

editor.onsubmit = e => { e.preventDefault(); saveNote(); };
$('note').oninput = updateEditor;
$('cancel').onclick = cancel;
$('mark').onclick = startDrawing;

function facts(point, comparison, item) {
  const axes = point.point.map((v, i) => 'XYZ'[i] + ' ' + number(v)).join(' · ');
  const facing = point.normal.map((v, i) => {
    if (Math.abs(v) < .0005) return '';
    const amount = Math.abs(v);
    return (amount > .99999 ? '' : number(amount) + ' ') + (v < 0 ? '−' : '+') + 'XYZ'[i];
  }).filter(Boolean).join(', ');
  return `<div class="facts">
    <div><b>${point.part}</b> · ${dimensions(point.size)}</div>
    <div>${axes} ${item.units}</div>
    <div>Faces ${facing === '+Z' ? 'up (+Z)' : facing === '−Z' ? 'down (−Z)' : facing}</div>
    ${comparison ? `<div class="change">Version ${version} · ${comparison.status}</div>` : ''}
  </div>`;
}

function receipt(item) {
  const record = { ...item };
  if (item.version !== version) {
    record.comparison = { version, revision: current().revision, spots: item.spots.map(compareSpot) };
  }
  return record;
}

function reportCard(item) {
  const record = receipt(item);
  const card = document.createElement('article');
  const { spots, picture, comparison } = record;
  const other = comparison?.spots;
  const more = spots.length < 2 ? '' : `<details class="samples"><summary>All ${spots.length} spots</summary></details>`;
  const reply = style !== 'C' ? '' : `<div class="reply">
    <b>Agent</b> · ${item.version === 1
      ? 'Version 2 is ready. Is this fixed?'
      : 'This is the last version. I have your note.'}
    ${item.version === 1 ? `<div class="actions">
      ${['Fixed','Still wrong'].map(verdict => `<button data-verdict="${verdict}" aria-pressed="${item.verdict === verdict}">${verdict}</button>`).join('')}
    </div>` : ''}
  </div>`;
  card.innerHTML = `<div>
    <button class="recall" title="Return to this view">
      <span class="number">${item.id}</span>
      <span>${partNames(item)}<span class="minor">${item.subject} · Version ${item.version}</span></span>
      ${icon('reset')}
    </button>
    <p class="message">${escape(item.note)}</p>
    ${reply}
  </div>
  <figure class="picture">
    <img alt="Marked picture of ${partNames(item)}" src="${picture.data}">
    <figcaption>Picture · ${picture.sizeKB} kB</figcaption>
  </figure>
  <div class="readout">
    ${facts(spots[0], other?.[0], item)}
    ${more}
    <details class="raw">
      <summary>Raw record</summary>
      <button class="copy">Copy JSON</button>
      <pre></pre>
    </details>
  </div>`;
  for (const target of card.querySelectorAll('.recall, .message, .picture')) {
    target.onclick = () => recall(item);
  }
  for (const button of card.querySelectorAll('[data-verdict]')) {
    button.onclick = () => {
      item.verdict = button.dataset.verdict;
      selected = item;
      update();
    };
  }
  const samples = card.querySelector('.samples');
  if (samples) samples.ontoggle = () => {
    if (!samples.open || samples.childElementCount > 1) return;
    samples.insertAdjacentHTML('beforeend', spots.map((p, i) => facts(p, other?.[i], item)).join('<hr>'));
  };
  const raw = card.querySelector('.raw'), pre = card.querySelector('pre');
  raw.ontoggle = () => { pre.textContent = raw.open ? JSON.stringify(record, null, 2) : ''; };
  card.querySelector('.copy').onclick = async e => {
    const button = e.currentTarget;
    try {
      await navigator.clipboard.writeText(JSON.stringify(record, null, 2));
      button.textContent = 'Copied';
    } catch {
      getSelection().selectAllChildren(pre);
      button.textContent = document.execCommand('copy') ? 'Copied' : 'Selected · Copy manually';
    }
  };
  return card;
}

function updatePanel() {
  const chat = style === 'C';
  const list = notes();
  $('panel').hidden = !open && !chat;
  $('toggle').hidden = $('closeNotes').hidden = chat;
  $('toggle').setAttribute('aria-expanded', open);
  $('toggle').setAttribute('aria-label', `Notes (${list.length})`);
  $('count').textContent = list.length;
  $('heading').textContent = chat ? 'Review conversation' : 'What the agent receives';
  $('subheading').textContent = chat ? 'Scripted replies · No AI is called.'
    : list.length ? 'Choose a note to return to its view.' : 'Notes and pictures appear here.';
  const line = $('checkLine');
  line.classList.toggle('warning', check.length > 0);
  line.innerHTML = check.length
    ? 'Warning · Check the measurements for ' + check.join(', ')
    : icon('check') + "Model matches the engine's measurements";
  const pane = $('records');
  const scroll = pane.scrollTop;
  pane.replaceChildren();
  if (list.length) {
    for (const item of [...list].reverse()) pane.append(reportCard(item));
  } else if (!draft) {
    const hint = chat ? (version === 1 ? 'Choose a spot and send a note. The scripted agent will show the next version.'
      : 'This is the last version. Return to version 1 to try a before and after review.')
      : style === 'A' ? 'Tap a part and write a note to see its spot, direction and picture.'
      : 'Mark a view and add a note to see the parts under your drawing.';
    pane.innerHTML = `<p class="empty">${hint}</p>`;
  }
  pane.scrollTop = scroll;
}

function update() {
  const chat = style === 'C', drawing = Boolean(draft?.drawing);
  document.body.dataset.style = style;
  $('variant').textContent = style + ' · ' + styles[style];
  $('version').innerHTML = `<span class="word">Version </span>${version} of 2`;
  $('version').setAttribute('aria-label', 'Version ' + version + ' of 2');
  $('prev').disabled = !!draft || version === 1;
  $('next').disabled = !!draft || version === 2;
  $('toggle').disabled = $('closeNotes').disabled = $('subject').disabled = !!draft;
  $('mark').hidden = style !== 'B' || drawing;
  $('tools').hidden = !drawing;
  $('compare').hidden = !(chat && selected?.version === 1 && !draft);
  $('before').setAttribute('aria-pressed', version === 1);
  $('after').setAttribute('aria-pressed', version === 2);
  $('pins').hidden = drawing;
  $('home').hidden = $('guide').hidden = drawing;
  $('home').disabled = !!draft;
  $('prompt').textContent = style === 'B' ? 'Turn the model to find a view.'
    : chat ? 'Tap a spot to start a note.' : 'Tap a part to drop a pin.';
  $('prompt').hidden = !!draft || !$('compare').hidden;
  $('touchHelp').hidden = !!draft || open || chat;
  $('home').style.marginLeft = 'auto';
  if (draft) {
    const container = $(chat ? 'chatSlot' : 'editorSlot');
    if (container !== editor.parentElement) container.append(editor);
    editor.classList.toggle('drawing', drawing);
    editor.hidden = false;
    updateEditor();
  }
  updatePanel();
  invalidate();
}

async function stepTo(v) {
  if (draft || version === v) return;
  version = v;
  await loadModel(false);
}

function switchStyle(delta) {
  const keys = Object.keys(styles);
  style = keys[(keys.indexOf(style) + delta + keys.length) % keys.length];
  const url = new URL(location.href);
  url.searchParams.set('variant', style);
  history.replaceState(null, '', url);
  stopEditing();
  highlight(null);
  selected = notes().at(-1);
  open = !!selected;
  version = style === 'C' && selected ? 2 : 1;
  loadModel(true);
}

$('subject').onchange = e => {
  subject = e.target.value;
  selected = notes().at(-1);
  open = !!selected;
  version = style === 'C' && selected ? 2 : 1;
  loadModel(true);
};
$('prev').onclick = $('before').onclick = () => stepTo(1);
$('next').onclick = $('after').onclick = () => stepTo(2);
$('home').onclick = home;
$('toggle').onclick = $('closeNotes').onclick = () => { open = !open; update(); };
$('back').onclick = () => switchStyle(-1);
$('forward').onclick = () => switchStyle(1);
window.onkeydown = e => {
  if (e.key === 'Escape' && draft) return cancel();
  if (e.target.matches('textarea, input, select') || e.target.isContentEditable || e.altKey || e.metaKey || e.ctrlKey) return;
  if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
    e.preventDefault();
    switchStyle(e.key === 'ArrowLeft' ? -1 : 1);
  }
};

async function selftest() {
  function require(ok, message) { if (!ok) throw new Error(message); }
  require(!check.length, 'First model differs from measurements');
  const { min, max } = current().parts.grip.measurements.bounds;
  const corner = vec([max[0], min[1], max[2]]);
  // Aim just inside the upper face so the edge doesn't select the side.
  const p = corner.clone().add(vec([-1e-5, 1e-5, 0])).project(camera);
  if (style === 'B') {
    startDrawing();
    const x = (1+p.x)*ink.width/2, y = (1-p.y)*ink.height/2;
    draft.drawing.strokes.push({ tool: 'arrow', points: [[x+90,y+45], [x,y]] });
    paint();
    sampleDrawing();
  } else {
    startPin(spot(pick(p.x, p.y)));
  }
  $('note').value = 'Seat the grip on the plug.';
  await saveNote();
  await stepTo(2);
  const record = receipt(notes()[0]);
  const first = record.spots[0];
  require(first.part === 'grip' && vec(first.point).distanceTo(corner) < .0001, 'Wrong grip corner');
  require(!check.length && version === 2, 'Second model differs from measurements');
  require(Math.abs(record.comparison.spots[0].signedDistance + 5) < .0001, 'Wrong grip movement');
  require(record.picture.sizeKB > 0 && record.camera.imageSize[0] > 0 && record.note &&
    /^[a-f0-9]{64}$/.test(record.revision), 'Incomplete record');
  result('SELFTEST PASS');
}

function result(text) {
  document.title = $('testResult').textContent = text;
  $('testResult').hidden = false;
}

try {
  setupScene();
  await loadModel(true);
  if (testing) await selftest();
} catch (error) {
  result((testing ? 'SELFTEST FAIL: ' : 'Could not show model · ') + error.message);
}

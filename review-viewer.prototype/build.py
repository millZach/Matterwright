"""Run with Python 3.10+ to assemble the offline page from the saved exports."""
from base64 import b64encode
from hashlib import sha512
from io import BytesIO
import json
from pathlib import Path
import tarfile
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parent
VERSION = "0.169.0"
DIGEST = "Ed906MA3dR4TS5riErd4QBsRGPcx+HBDX2O5yYE5GqJeFQTPU+M56Va/f/Oph9X7uZo3W3o4l2ZhBZ6f6qUv0w=="


def encode(data):
    return b64encode(data).decode("ascii")


def three():
    url = f"https://registry.npmjs.org/three/-/three-{VERSION}.tgz"
    with urlopen(url, timeout=60) as response:
        data = response.read()
    if encode(sha512(data).digest()) != DIGEST:
        raise ValueError("Unexpected three.js archive")
    paths = {
        "three": "build/three.module.min.js",
        "orbit": "examples/jsm/controls/OrbitControls.js",
        "gltf": "examples/jsm/loaders/GLTFLoader.js",
        "geometry": "examples/jsm/utils/BufferGeometryUtils.js",
    }
    imports = {}
    with tarfile.open(fileobj=BytesIO(data), mode="r:gz") as package:
        license_text = package.extractfile("package/LICENSE").read().decode()
        for name, path in paths.items():
            module = package.extractfile("package/" + path).read()
            # Inline modules need a bare specifier for the loader's relative import.
            module = module.replace(b"../utils/BufferGeometryUtils.js", b"geometry")
            imports[name] = "data:text/javascript;base64," + encode(module)
    return f"three.js {VERSION}\n{license_text}", json.dumps({"imports": imports})


def model(name, version):
    stem = ROOT / "models" / f"{name}-{version}"
    reply = json.loads(stem.with_suffix(".json").read_bytes())
    return dict(reply, glb=encode(stem.with_suffix(".glb").read_bytes()))


notice, modules = three()
models = {name: [model(name, i) for i in (1, 2)] for name in ("gauge", "bud", "echo")}
page = (ROOT / "page.html.in").read_text(encoding="utf-8")
for key, value in {
    "LICENSE": notice,
    "IMPORTS": modules,
    "MODELS": json.dumps(models),
    "STYLE": (ROOT / "viewer.css").read_text(encoding="utf-8"),
    "SCRIPT": (ROOT / "viewer.js").read_text(encoding="utf-8"),
}.items():
    page = page.replace("{{" + key + "}}", value)
output = ROOT.with_suffix(".prototype.html")
output.write_text(page, encoding="utf-8", newline="\n")
print(f"{output.name} ({output.stat().st_size:,} bytes)")

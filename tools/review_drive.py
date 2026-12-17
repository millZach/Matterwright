# Usage: python tools/review_drive.py <mw> <output-dir> [--large <benchmark-one.mw>]  (Playwright, Edge, psutil)
"""Drive real reviews in isolated stores. Use the browser's software WebGL backend."""
import argparse
import json
import math
from pathlib import Path
import subprocess
import tempfile
import time

import psutil
from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]
MIB = 1024**2
EDITS = {
    "gauge": ("[8,6,12]", "[12,6,12]", "Make the grip a little wider."),
    "bud": ("[1.4,-0.5,0.6]", "[1.9,-0.5,0.6]", "Lean the tip farther out."),
    "echo": ("[0,0,3]", "[0,0,2.5]", "Bring the bead closer to the membrane."),
}


def memory(label, server=None):
    # Include only Edge processes belonging to this Playwright launch.
    rss = private = count = 0
    for child in psutil.Process().children(recursive=True):
        try:
            if child.name().lower() in ("msedge", "msedge.exe"):
                info = child.memory_info()
                count += 1
                rss += info.rss
                private += getattr(info, "private", 0)
        except psutil.NoSuchProcess:
            pass
    assert count, "Edge processes not found"
    print(f"{label} · {count} Edge processes · working set {rss/MIB:.2f} MiB"
          + (f", private {private/MIB:.2f} MiB" if private else ""))
    if server:
        print(f"server · working set {psutil.Process(server).memory_info().rss/MIB:.2f} MiB")


def visit(page, review):
    page.goto(review["url"])
    page.wait_for_selector("body[data-ready], #message.error", timeout=60000)
    assert not page.locator("#message.error").count(), page.locator("#message").text_content()
    ms = page.evaluate("performance.getEntriesByName('first-picture')[0].startTime")
    print(f"navigation to first picture {ms:.1f} ms")
    page.wait_for_timeout(1500)
    memory(review["revision"][:8], review["pid"])


def pin(page, want=None, touch=False):
    box = page.locator("#view").bounding_box()
    for dy in (0, -.1, .1, -.2, .2, -.3, .3):
        for dx in (0, -.1, .1, -.2, .2):
            x = box["x"] + box["width"] * (.5 + dx)
            y = box["y"] + box["height"] * (.5 + dy)
            if touch:
                page.touchscreen.tap(x, y)
            else:
                page.mouse.click(x, y)
            if page.locator("#editor").is_visible():
                if not want or page.locator("#part").text_content().startswith(want + " "):
                    return
                page.locator("#cancel").click()
    raise AssertionError(f"no clickable surface for {want}")


def submit(page, note):
    page.locator("#note").fill(note)
    page.locator("#submit").click()
    page.wait_for_selector("#editor", state="hidden", timeout=5000)
    assert page.locator("#status").inner_text() == "Note saved"


def verify(store, result, item):
    assert item["revision"] == result["revision"]
    bounds = result["parts"][item["part"]]["measurements"]["bounds"]
    tol = math.dist(bounds["min"], bounds["max"]) * 1e-5
    for x, lo, hi in zip(item["point"], bounds["min"], bounds["max"]):
        assert lo-tol <= x <= hi+tol
    assert item["distance"] <= tol
    assert math.isclose(math.hypot(*item["normal"]), 1, abs_tol=1e-6)
    assert (store / item["picture"]).read_bytes().startswith(b"\x89PNG")
    print(f"pin {item['number']} · {item['part']} · distance {item['distance']:.4g} {result['units']}")


def phone(browser, review, shot):
    page = browser.new_page(viewport={"width": 390, "height": 844}, has_touch=True,
                            is_mobile=True, device_scale_factor=2)
    page.goto(review["url"])
    page.wait_for_selector("body[data-ready]")
    page.locator("#toggle").tap()
    page.wait_for_timeout(300)
    page.screenshot(path=shot)
    cdp = page.context.new_cdp_session(page)

    def touch(kind, points):
        cdp.send("Input.dispatchTouchEvent", {"type": kind, "touchPoints": [
            {"x": x, "y": y, "id": i} for i, (x, y) in enumerate(points)]})

    touch("touchStart", [(100, 200)])
    touch("touchMove", [(175, 230)])
    touch("touchEnd", [])
    for y in (250, 720):
        touch("touchStart", [(165, y), (225, y)])
        for delta in (60, 90, 120):
            touch("touchMove", [(195-delta, y), (195+delta, y)])
        touch("touchEnd", [])
    assert page.evaluate("visualViewport.scale === 1 && document.documentElement.scrollWidth <= innerWidth")
    assert not page.locator("#editor").is_visible()
    page.locator("#reset").tap()
    page.locator("#close").tap()
    pin(page, touch=True)
    page.locator("#cancel").tap()
    page.close()


def ten_pins(page, working, command, revision, out):
    box = page.locator("#view").bounding_box()
    for i in range(10):
        page.mouse.click(box["x"] + box["width"]/2 + (-40 if i%2 == 0 else 40),
                         box["y"] + box["height"]/2 + (i//2 - 2)*70)
        assert page.locator("#editor").is_visible()
        submit(page, f"Check spot {i+1}.")
    start = time.perf_counter()
    output = working / "ten.json"
    with output.open("wb") as stdout:
        process = psutil.Popen(command, stdout=stdout)
    peak = 0
    while process.poll() is None:
        try:
            info = process.memory_info()
            peak = max(peak, getattr(info, "peak_wset", info.rss))
        except psutil.NoSuchProcess:
            break
        time.sleep(.002)
    assert process.returncode == 0
    data = json.loads(output.read_bytes())
    print(f"ten pins · {(time.perf_counter()-start)*1000:.1f} ms · peak {peak/MIB:.2f} MiB")
    assert len({tuple(p["point"]) for p in data["pins"]}) == 10
    for item in data["pins"]:
        verify(working, revision, item)
    page.screenshot(path=out / "large.png")


def drive(args, browser, page, script, store, measure=False):
    command = [str(args.mw.resolve()), "--project", str(store)]

    def run(*parts):
        result = subprocess.check_output([command[0], *parts, *command[1:]], timeout=90)
        return json.loads(result)

    def shot(name):
        return args.output / f"{script.stem}-{name}.png"

    print(script.name)
    base = run("run", script)
    before = run("review", base["revision"])
    try:
        visit(page, before)
        if measure:
            if script == ROOT / "examples/gauge.mw":
                return
            assert base["parts"]["p0"]["measurements"]["face_count"] == 516096
            ten_pins(page, store, [command[0], "pins", base["revision"], *command[1:]], base, args.output)
            return
        old, new, note = EDITS[script.stem]
        part = {"gauge": "grip", "bud": "petals", "echo": "membrane"}[script.stem]
        pin(page, part)
        page.locator("#note").fill(note)
        page.screenshot(path=shot("edit"))
        if script.stem == "gauge":
            # Fail a write before delivery. Keep the draft available for retry.
            page.route("**/pin", lambda route: route.abort(), times=1)
            page.locator("#submit").click()
            page.wait_for_selector("#failure.error")
            assert page.locator("#note").input_value() == note
            page.screenshot(path=shot("retry"))
        submit(page, note)
        item, = run("pins", base["revision"])["pins"]
        verify(store, base, item)
        page.screenshot(path=shot("saved"))
        if script.stem == "echo":
            page.mouse.move(310, 160)
            page.mouse.down()
            page.mouse.move(310, 530, steps=8)
            page.mouse.up()
            page.wait_for_timeout(200)
            assert page.locator("#editor").is_hidden()
            pin(page, "membrane")
            submit(page, "Check the underside too.")
            verify(store, base, run("pins", base["revision"])["pins"][1])
            page.screenshot(path=shot("underside"))
        changed = store.parent / "changed.mw"
        changed.write_text(script.read_text().replace(old, new))
        after = run("run", changed, "--parent", base["revision"])
        both = run("review", after["revision"], "--before", base["revision"])
        assert both["pid"] == before["pid"]
        visit(page, both)
        page.locator("#before").click()
        assert page.locator("#revision").text_content() == base["revision"][:8]
        page.screenshot(path=shot("before"))
        page.locator("#after").click()
        page.get_by_role("button", name="Fixed").first.click()
        page.wait_for_selector(".answers button[aria-pressed=true]")
        answer, = run("pins", after["revision"])["answers"]
        assert answer["pin"] == item["number"] and answer["answer"] == "fixed"
        assert answer["before"] == base["revision"] and not answer["missing"]
        page.screenshot(path=shot("after"))
        phone(browser, both, shot("phone"))
        pin(page)
        submit(page, "Check this spot on the new version.")
        verify(store, after, run("pins", after["revision"])["pins"][0])
        page.locator(".remove").last.click()
        page.get_by_text("Note removed", exact=True).wait_for()
        assert not run("pins", after["revision"])["pins"]
        if script.stem == "gauge":
            # Core rejects recipes without outputs. Exercise the page guard independently.
            page.route("**/scene", lambda route: route.fulfill(json={"after": {"parts": []}}), times=1)
            page.reload()
            page.get_by_text("This revision has no parts to review.").wait_for()
            page.screenshot(path=shot("empty"))
    finally:
        page.goto("about:blank")
        run("review", "--stop")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("mw", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--large", type=Path)
    args = parser.parse_args()
    args.output.mkdir(exist_ok=True, parents=True)
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel="msedge", args=["--use-angle=swiftshader"])
        page = browser.new_page(viewport={"width": 1280, "height": 800})
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto("about:blank")
        page.wait_for_timeout(2000)
        memory("empty tab")
        if args.large:
            for script in (ROOT / "examples/gauge.mw", args.large):
                with tempfile.TemporaryDirectory(dir=args.output) as tmp:
                    drive(args, browser, page, script, Path(tmp) / "store", True)
        for name in EDITS:
            with tempfile.TemporaryDirectory(dir=args.output) as tmp:
                drive(args, browser, page, ROOT / "examples" / f"{name}.mw", Path(tmp) / "store")
        browser.close()
        assert not errors, errors


if __name__ == "__main__":
    main()

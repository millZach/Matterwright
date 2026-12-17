# Usage: python tools/review_drive.py <mw> <output-dir> [--large <benchmark-one.mw>]  (Playwright, Edge, psutil)
"""Drive real reviews in isolated stores. Use the browser's software WebGL backend."""
import argparse
import json
import math
from pathlib import Path
from statistics import median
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
SIGNAL = """blank=box size=[8,5,0.5] | translate offset=[0,0,-2.75]
slot=box size=[1.6,2.5,1] | translate offset=[2,0.5,-2.75]
plate=difference blank slot
shield=box size=[7,0.4,5] | translate offset=[0,-1.5,0]
signal=box size=[1.4,1.2,1.5] | translate offset=[-1,1.5,-0.25]
part base=plate
part shield=shield
part signal=signal
"""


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


def watch(page, errors):
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.on("console", lambda msg: errors.append(msg.text) if msg.type == "error" else None)


def marker(page, index=0):
    box = page.locator(".marker").nth(index).bounding_box()
    return (box["x"] + box["width"]/2, box["y"] + box["height"]/2)


def visibility(page, *hidden):
    marks = page.locator(".marker")
    assert marks.count() == len(hidden)
    for i, expected in enumerate(hidden):
        mark = marks.nth(i)
        actual = mark.get_attribute("data-hidden")
        assert actual == str(expected).lower(), (i+1, "hidden", actual, "expected", expected)
        opacity = mark.evaluate("m => +getComputedStyle(m).opacity")
        assert 0 < opacity < .7 if expected else opacity == 1


def frame(page):
    page.evaluate("new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))")


def wheel(page, near=False):
    # The pin projects a fixed point independently of the gesture.
    anchor = marker(page)
    page.mouse.move(*anchor)
    second = marker(page, 1) if near else None
    for delta in ([-160, -240, -2000, -200] if near else [-120, -100]):
        page.mouse.wheel(0, delta)
        frame(page)
        drift = math.dist(anchor, marker(page))
        assert drift <= 2, (anchor, marker(page))
        if near and delta == -2000:
            limit = marker(page, 1)
            assert math.dist(second, limit) > 50
    if near:
        assert math.dist(limit, marker(page, 1)) < .1
        print(f"wheel at near limit · drift {drift:.2f} CSS px")


def open_phone(browser, review, errors):
    page = browser.new_page(viewport={"width": 390, "height": 844}, has_touch=True,
                            is_mobile=True, device_scale_factor=2)
    watch(page, errors)
    page.goto(review["url"])
    page.wait_for_selector("body[data-ready]")
    page.locator("#toggle").tap()
    return page


def phone(browser, review, shot, errors, signal=False):
    page = open_phone(browser, review, errors)
    if signal:
        page.locator("#before").tap()
        visibility(page, True, False)
    page.wait_for_timeout(300)
    page.screenshot(path=shot, scale="css")
    cdp = page.context.new_cdp_session(page)

    def touch(kind, points):
        cdp.send("Input.dispatchTouchEvent", {"type": kind, "touchPoints": [
            {"x": x, "y": y, "id": i} for i, (x, y) in enumerate(points)]})

    if signal:
        touch("touchStart", [(280, 265)])
        for x in (240, 200, 180, 175):
            touch("touchMove", [(x, 265)])
        # Settle the finger before lifting so Edge does not suppress the next tap as a fling.
        page.wait_for_timeout(150)
        touch("touchEnd", [])
        frame(page)
        visibility(page, False, True)
        page.locator("#reset").tap()
        visibility(page, True, False)
        # The same saved point lies on the signal in Before and in air in After.
        for version in ("before", "after"):
            page.locator("#" + version).tap()
            assert page.locator("#" + version).get_attribute("aria-pressed") == "true"
            page.locator("article p").first.tap()
            x, y = marker(page)
            assert x > 230
            other = marker(page, 1)
            touch("touchStart", [(x-16, y), (x+16, y)])
            for spread in (24, 48, 90, 110):
                # Also move the midpoint on the surface, exercising parallax.
                u, v = (x-32, y+20) if version == "before" else (x, y)
                touch("touchMove", [(u-spread, v), (u+spread, v)])
                frame(page)
                drift = math.dist(marker(page), (u, v))
                assert drift <= 2, (version, spread, marker(page), (u, v))
                if spread == 90:
                    limit = marker(page, 1)
                    assert math.dist(other, limit) > 50
            touch("touchEnd", [])
            assert math.dist(limit, marker(page, 1)) < .1
            print(f"pinch {version} at near limit · drift {drift:.2f} CSS px")
        page.locator("#reset").tap()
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


def turn(page, dx, dy=0, steps=8):
    page.mouse.move(310, 280)
    page.mouse.down()
    page.mouse.move(310+dx, 280+dy, steps=steps)
    page.mouse.up()
    frame(page)


def time_turn(page):
    # Time only animation callbacks that redraw the pins. The interval also
    # includes the browser's painting, frame pacing and delivery of mouse input.
    page.evaluate("""() => {
        const markers = document.getElementById("markers");
        window.samples = [];
        window.raf = window.requestAnimationFrame;
        window.requestAnimationFrame = callback => raf(time => {
            const old = markers.firstChild, start = performance.now();
            callback(time);
            const end = performance.now();
            if (old !== markers.firstChild) samples.push([start, end-start]);
        });
    }""")
    turn(page, 300, steps=40)
    samples = page.evaluate("() => {window.requestAnimationFrame = raf; return samples}")[5:]
    assert len(samples) >= 20
    times, costs = zip(*samples)
    intervals = [b-a for a, b in zip(times, times[1:])]
    print(f"turn with ten pins · {len(samples)} frames · median redraw {median(costs):.2f} ms"
          f" · median frame interval {median(intervals):.2f} ms")


def ten_pins(page, working, command, revision, out, large):
    box = page.locator("#view").bounding_box()
    for i in range(10):
        page.mouse.click(box["x"] + box["width"]/2 + (-40 if i%2 == 0 else 40),
                         box["y"] + box["height"]/2 + (i//2 - 2)*(70 if large else 24))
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
    if large:
        page.screenshot(path=out / "large.png")
    time_turn(page)


def grown_views(page, shot, touch=False):
    suffix = "-phone" if touch else ""
    assert page.locator("#after").get_attribute("aria-pressed") == "true"
    visibility(page, True, False)
    page.screenshot(path=shot("grown-hidden" + suffix), scale="css")
    note = page.locator("article p").first
    if touch:
        note.tap()
        page.wait_for_timeout(300)
    else:
        note.click()
        page.mouse.move(50, 100)
    visibility(page, False, True)
    page.screenshot(path=shot("grown-visible" + suffix), scale="css")


def signal_check(browser, page, run, base, store, shot, errors):
    def compare(source):
        changed = store.parent / "changed.mw"
        changed.write_text(source)
        after = run("run", changed, "--parent", base["revision"])
        both = run("review", after["revision"], "--before", base["revision"])
        visit(page, both)
        return both

    # From the right the signal is exposed. From the front the shield covers
    # it. From the left the opposite face of the signal itself is in the way.
    turn(page, -105)
    page.mouse.click(538, 435)
    submit(page, "Check the clearance behind the shield.")
    item, = run("pins", base["revision"])["pins"]
    verify(store, base, item)
    assert item["part"] == "signal" and item["normal"] == [1, 0, 0]
    side = marker(page)
    visibility(page, False)
    turn(page, 105)
    visibility(page, True)
    page.mouse.click(370, 435)
    submit(page, "Lower the top of this shield.")
    assert run("pins", base["revision"])["pins"][1]["part"] == "shield"
    visibility(page, True, False)
    page.mouse.move(50, 100)
    page.screenshot(path=shot("hidden"))
    turn(page, -105)
    visibility(page, False, True)
    assert math.dist(side, marker(page)) < 1
    turn(page, 335)
    visibility(page, True, True)
    page.locator(".marker").first.click()
    assert math.dist(side, marker(page)) < 1
    page.locator("#reset").click()
    page.locator(".recall").first.press("Enter")
    assert math.dist(side, marker(page)) < 1

    # The signal's +X face grows from -0.3 to +0.2, past the old spot.
    grown = SIGNAL.replace("[1.4,1.2,1.5]", "[2.4,1.9,2.3]")
    both = compare(grown)
    grown_views(page, shot)
    assert math.dist(side, marker(page)) < 1
    turn(page, 335)
    visibility(page, True, True)
    mobile = open_phone(browser, both, errors)
    mobile.wait_for_timeout(300)  # Let the Notes button's tap highlight fade.
    grown_views(mobile, shot, touch=True)
    mobile.close()
    print("grown signal · hidden behind shield, visible from saved side, hidden from opposite side")

    compare(grown.replace("part signal=", "part replacement="))
    page.locator("article p").first.click()
    visibility(page, True, True)
    print("renamed part over the old spot · hidden")

    compare(SIGNAL.replace("[-1,1.5,-0.25]", "[-2.8,0,-0.25]"))
    visibility(page, True, False)
    turn(page, -105)
    visibility(page, False, True)
    print("moved signal · old spot hidden behind shield, visible in open air")

    both = compare(SIGNAL.split("part shield")[0])
    visibility(page, False, False)
    front = marker(page)
    page.locator("#before").click()
    visibility(page, True, False)
    assert marker(page) == front
    page.locator("article p").first.click()
    assert math.dist(side, marker(page)) < 1
    wheel(page, near=True)
    page.locator("#after").click()
    assert math.dist(side, marker(page)) < 2
    page.locator(".spot").first.click()
    page.mouse.move(*side)
    frame(page)
    assert page.locator("#info").is_hidden()
    wheel(page, near=True)
    phone(browser, both, shot("phone"), errors, signal=True)
    print("shield, opposite face, exposed air, mouse and touch recall passed")

    # Pin the far inner wall of the slot. Lower the eye until the near wall
    # blocks it, while the pinned face still points toward the viewer.
    visit(page, run("review", base["revision"]))
    page.locator("article p").first.click()
    page.mouse.click(478, 586)
    submit(page, "Round the inside of this slot.")
    wall = run("pins", base["revision"])["pins"][-1]
    verify(store, base, wall)
    assert wall["part"] == "base" and wall["normal"] == [1, 0, 0]
    assert math.isclose(wall["point"][0], 1.2, abs_tol=1e-6)
    visibility(page, False, True, False)
    turn(page, 0, -55)
    visibility(page, False, True, True)
    compare(grown)
    page.locator("article p").last.click()
    visibility(page, False, True, False)
    turn(page, 0, -55)
    visibility(page, False, True, True)
    print("inner wall · hidden through near wall on original and unchanged base")


def drive(args, browser, page, script, store, measure=False, errors=None):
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
        if measure == "memory":
            return
        if measure:
            large = script == args.large
            if large:
                assert base["parts"]["p0"]["measurements"]["face_count"] == 516096
            ten_pins(page, store, [command[0], "pins", base["revision"], *command[1:]],
                     base, args.output, large)
            return
        if script.stem == "signal":
            return signal_check(browser, page, run, base, store, shot, errors)
        old, new, note = EDITS[script.stem]
        part = {"gauge": "grip", "bud": "petals", "echo": "membrane"}[script.stem]
        pin(page, part)
        page.locator("#note").fill(note)
        page.screenshot(path=shot("edit"))
        if script.stem == "gauge":
            # Fail a write before delivery. Keep the draft available for retry.
            page.evaluate("""() => {
                const send = window.fetch;
                window.fetch = (...args) => {
                    if (args[0] !== "pin") return send(...args);
                    window.fetch = send;
                    return Promise.reject(new TypeError("Offline"));
                };
            }""")
            page.locator("#submit").click()
            page.wait_for_selector("#failure.error")
            assert page.locator("#note").input_value() == note
            page.screenshot(path=shot("retry"))
        submit(page, note)
        item, = run("pins", base["revision"])["pins"]
        verify(store, base, item)
        page.screenshot(path=shot("saved"))
        visibility(page, False)
        original = marker(page)
        wheel(page)
        turn(page, 180, -90)
        assert math.dist(original, marker(page)) > 5
        page.locator("article p").click()
        assert math.dist(original, marker(page)) < 1
        visibility(page, False)
        if script.stem == "echo":
            turn(page, 0, -210)
            visibility(page, True)
            assert page.locator("#editor").is_hidden()
            pin(page, "membrane")
            submit(page, "Check the underside too.")
            verify(store, base, run("pins", base["revision"])["pins"][1])
            visibility(page, True, False)
            page.screenshot(path=shot("underside"))
        changed = store.parent / "changed.mw"
        changed.write_text(script.read_text().replace(old, new))
        after = run("run", changed, "--parent", base["revision"])
        both = run("review", after["revision"], "--before", base["revision"])
        assert both["pid"] == before["pid"]
        visit(page, both)
        page.locator("#before").click()
        assert page.locator("#revision").text_content() == base["revision"][:8]
        expected = (False, True) if script.stem == "echo" else (False,)
        visibility(page, *expected)
        page.screenshot(path=shot("before"))
        page.locator("#after").click()
        visibility(page, *expected)
        turn(page, 125, -60)
        moved = marker(page)
        assert math.dist(original, moved) > 5
        page.get_by_role("button", name="Still wrong").first.click()
        page.wait_for_selector(".answers button[aria-pressed=true]")
        assert marker(page) == moved
        page.get_by_role("button", name="Fixed").first.click()
        page.wait_for_selector(".answers button[aria-pressed=true]:text('Fixed')")
        assert marker(page) == moved
        answer, = run("pins", after["revision"])["answers"]
        assert answer["pin"] == item["number"] and answer["answer"] == "fixed"
        assert answer["before"] == base["revision"] and not answer["missing"]
        page.screenshot(path=shot("after"))
        phone(browser, both, shot("phone"), errors)
        page.locator("#reset").click()
        pin(page)
        submit(page, "Check this spot on the new version.")
        new_pin, = run("pins", after["revision"])["pins"]
        verify(store, after, new_pin)
        if script.stem == "gauge":
            page.locator("article img").last.evaluate("img => img.decode()")
            (store / new_pin["picture"]).unlink()
        turn(page, 125, -60)
        moved = marker(page)
        page.locator(".remove").last.click()
        page.get_by_text("Note removed", exact=True).wait_for()
        assert marker(page) == moved
        assert not run("pins", after["revision"])["pins"]
        assert page.locator("article").count() == len(expected)
        print("wheel, text recall, Fixed, Still wrong and Remove passed")
        if script.stem == "gauge":
            print("Remove with picture already gone · note left the page and store without reload")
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
        watch(page, errors)
        page.goto("about:blank")
        page.wait_for_timeout(2000)
        memory("empty tab")
        if args.large:
            # Keep the memory run in the documented order, before adding notes.
            gauge = ROOT / "examples/gauge.mw"
            for script, mode in ((gauge, "memory"), (args.large, "turn"), (gauge, "turn")):
                with tempfile.TemporaryDirectory(dir=args.output) as tmp:
                    drive(args, browser, page, script, Path(tmp) / "store", mode)
        for name in [*EDITS, "signal"]:
            with tempfile.TemporaryDirectory(dir=args.output) as tmp:
                script = ROOT / "examples" / f"{name}.mw"
                if name == "signal":
                    script = Path(tmp) / "signal.mw"
                    script.write_text(SIGNAL)
                drive(args, browser, page, script, Path(tmp) / "store", errors=errors)
        browser.close()
        assert not errors, errors
        print("No page or console errors.")


if __name__ == "__main__":
    main()

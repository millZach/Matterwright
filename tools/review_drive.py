# Usage: python tools/review_drive.py <mw> <output-dir> [--large <benchmark-one.mw> [--measure-only]] [--angle d3d11]
"""Drive real reviews in isolated stores. Requires Playwright, Edge and psutil."""
import argparse
import base64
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
DETAIL = """units mm
base=box size=[100,42,12]
ball=sphere radius=15 segments=32 rings=16 | translate offset=[-25,0,21]
drum=cylinder bottom_radius=10 top_radius=10 height=17 | translate offset=[25,2,14.5]
stud=box size=[1,1,1] | translate offset=[2,-12,6.5]
part base=base
part ball=ball
part drum=drum
part stud=stud
"""
# Thin disk above a plate. The two posts set the scale for a close approach.
DISK = """units mm
disk=cylinder height=0.032 bottom_radius=6 top_radius=6 segments=64
left=box size=[2,2,60] | translate offset=[-99,0,0]
right=box size=[2,2,60] | translate offset=[99,0,0]
base=box size=[100,100,2] | translate offset=[0,0,-1.5]
part base=base
part disk=disk
part left=left
part right=right
"""
POCKET = """units cm
b=box size=[4,4,2] | translate offset=[0,0,1] | inset_faces group="z_max" distance=1 | extrude_faces group="z_max" distance=-3
part block=b
"""
# Compare identically framed revisions. All extents are unchanged.
COMPARISONS = {
    "detail": (DETAIL, DETAIL.replace("25,2,14.5", "25,4,14.5")),
    "disk": (DISK, DISK.replace("-1.5]", "-1.016]")),  # Plate top at the bottom of the disk.
    "pocket": (POCKET.replace("z_max", "z_min").replace("distance=-3", "distance=1"), POCKET),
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
    # Search outward from the center for an exposed face of the requested part.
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


def assert_hidden_flags(page, *hidden):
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


def select_text(page, selector):
    before = marker(page)
    field = page.locator(selector).first
    box = field.bounding_box()
    # Drag across the start of the line, staying inside the same text element.
    y = box["y"] + box["height"]/2
    page.mouse.move(box["x"]+2, y)
    page.mouse.down()
    page.mouse.move(box["x"]+100, y, steps=8)
    page.mouse.up()
    selected = page.evaluate("getSelection().toString()")
    assert selected.strip() and selected in field.inner_text(), selected
    assert marker(page) == before, (selector, before, marker(page))


def wheel_while_pressed(page, point):
    # Hold still through the wheel step. Release must neither pin nor recall.
    page.mouse.move(*point)
    page.mouse.down()
    before = marker(page, 1)
    page.mouse.wheel(0, -200)
    frame(page)
    zoomed = marker(page, 1)
    page.mouse.up()
    frame(page)
    assert math.dist(before, zoomed) > 5
    assert page.locator("#editor").is_hidden(), "release opened a note"
    assert marker(page, 1) == zoomed, ("release recalled a pin", zoomed, marker(page, 1))
    page.locator("#reset").click()


def wheel_during_pinch(page, touch):
    # Keep the midpoint on the signal. Each outward step must enlarge the gap
    # to the shield pin, including the first step after a wheel event.
    x, y = marker(page)
    page.mouse.move(x, y)
    touch("touchStart", [(x-24, y), (x+24, y)])
    touch("touchMove", [(x-32, y), (x+32, y)])
    frame(page)
    before = math.dist(marker(page), marker(page, 1))
    page.mouse.wheel(0, -200)
    frame(page)
    zoomed = math.dist(marker(page), marker(page, 1))
    touch("touchMove", [(x-35, y), (x+35, y)])
    touch("touchEnd", [])
    frame(page)
    continued = math.dist(marker(page), marker(page, 1))
    assert before + 5 < zoomed < continued, (before, zoomed, continued)
    assert math.dist(marker(page), (x, y)) <= 2
    print(f"pinch with wheel · pin separation {before:.1f} → {zoomed:.1f} → {continued:.1f} CSS px")


def wheel(page, empty=False):
    # The pin projects a fixed point independently of the gesture.
    anchor = marker(page)
    page.mouse.move(*anchor)
    second = marker(page, 1) if empty else None
    for delta in ([-160, -240, -2000, -200] if empty else [-120, -100]):
        page.mouse.wheel(0, delta)
        frame(page)
        drift = math.dist(anchor, marker(page))
        assert drift <= 2, (anchor, marker(page))
        if empty and delta == -2000:
            limit = marker(page, 1)
            assert math.dist(second, limit) > 50
    if empty:
        assert math.dist(limit, marker(page, 1)) < .1
        print(f"wheel at near limit · drift {drift:.2f} CSS px")


def open_phone(browser, review, errors, panel=True):
    page = browser.new_page(viewport={"width": 390, "height": 844}, has_touch=True,
                            is_mobile=True, device_scale_factor=2)
    watch(page, errors)
    page.goto(review["url"])
    page.wait_for_selector("body[data-ready]")
    if panel:
        page.locator("#toggle").tap()
    return page


def touch_input(page):
    cdp = page.context.new_cdp_session(page)

    def touch(kind, points):
        cdp.send("Input.dispatchTouchEvent", {"type": kind, "touchPoints": [
            {"x": x, "y": y, "id": i} for i, (x, y) in enumerate(points)]})

    return touch


def phone(browser, review, shot, errors, signal=False):
    page = open_phone(browser, review, errors)
    if signal:
        page.locator("#before").tap()
        assert_hidden_flags(page, True, False)
    page.wait_for_timeout(300)
    page.screenshot(path=shot, scale="css")
    touch = touch_input(page)

    if signal:
        # Turn from the shield toward the exposed signal on its right.
        touch("touchStart", [(280, 265)])
        for x in (240, 200, 180, 175):
            touch("touchMove", [(x, 265)])
        # Settle the finger before lifting so Edge does not suppress the next tap as a fling.
        page.wait_for_timeout(150)
        touch("touchEnd", [])
        frame(page)
        assert_hidden_flags(page, False, True)
        page.locator("#reset").tap()
        assert_hidden_flags(page, True, False)
        page.locator("article p").first.tap()
        wheel_during_pinch(page, touch)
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
                if spread == 90 and version == "after":
                    limit = marker(page, 1)
                    assert math.dist(other, limit) > 50
            touch("touchEnd", [])
            if version == "after":
                assert math.dist(limit, marker(page, 1)) < .1
            print(f"pinch {version} · drift {drift:.2f} CSS px")
        page.locator("#reset").tap()
    # Turn from empty canvas, then pinch both on the model and over the notes.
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
    # Start inside the canvas, clear of the comparison controls.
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
    turn(page, 300, steps=40)  # Sweep the marked faces out of view.
    samples = page.evaluate("() => {window.requestAnimationFrame = raf; return samples}")[5:]
    assert len(samples) >= 20
    times, costs = zip(*samples)
    intervals = [b-a for a, b in zip(times, times[1:])]
    print(f"turn with ten pins · {len(samples)} frames · median redraw {median(costs):.2f} ms"
          f" · median frame interval {median(intervals):.2f} ms")


def measure_command(command, output, label):
    start = time.perf_counter()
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
    # A short run can exit between poll() and memory_info(). Reap it in either case.
    assert process.wait(timeout=90) == 0
    print(f"{label} · {(time.perf_counter()-start)*1000:.1f} ms · peak {peak/MIB:.2f} MiB")
    return json.loads(output.read_bytes())


def ten_pins(page, working, command, revision, out, large):
    box = page.locator("#view").bounding_box()
    # Two columns across the narrow benchmark or the gauge grip and plug.
    for i in range(10):
        page.mouse.click(box["x"] + box["width"]/2 + (-40 if i%2 == 0 else 40),
                         box["y"] + box["height"]/2 + (i//2 - 2)*(70 if large else 24))
        assert page.locator("#editor").is_visible()
        submit(page, f"Check spot {i+1}.")
    data = measure_command(command, working / "ten.json", "ten pins")
    assert len({tuple(p["point"]) for p in data["pins"]}) == 10
    for item in data["pins"]:
        verify(working, revision, item)
    if large:
        page.screenshot(path=out / "large.png")


def measure_turns(page):
    print("Fitted view")
    time_turn(page)
    # The Facets control arrived with close zoom. Earlier pages only have
    # the fitted turn in common with this one.
    if not page.locator("#facets").count():
        return
    page.locator("#reset").click()
    anchor = marker(page)
    page.mouse.move(*anchor)
    page.mouse.wheel(0, -6000)
    frame(page)
    assert math.dist(anchor, marker(page)) <= 2
    print("Zoom stop")
    time_turn(page)


def inspect_detail(page):
    # Follow the first pin far inside the fitted sphere, switch shading,
    # then orbit the detail. Exercise this on each unrelated subject.
    anchor = marker(page)
    wheel(page)
    page.mouse.wheel(0, -3000)
    frame(page)
    assert math.dist(anchor, marker(page)) <= 2, (anchor, marker(page))
    page.locator("#facets").click()
    turn(page, 75, -25)
    assert math.dist(anchor, marker(page)) <= 2, (anchor, marker(page))
    page.locator("#facets").click()
    page.locator("#reset").click()


def grown_views(page, shot, touch=False):
    suffix = "-phone" if touch else ""
    assert page.locator("#after").get_attribute("aria-pressed") == "true"
    assert_hidden_flags(page, True, False)
    page.screenshot(path=shot("grown-hidden" + suffix), scale="css")
    note = page.locator("article p").first
    if touch:
        note.tap()
        page.wait_for_timeout(300)
    else:
        note.click()
        page.mouse.move(50, 100)
    assert_hidden_flags(page, False, True)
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
    turn(page, -105)  # Look past the shield from the right.
    page.mouse.click(538, 435)  # Signal's +X face.
    submit(page, "Check the clearance behind the shield.")
    item, = run("pins", base["revision"])["pins"]
    verify(store, base, item)
    assert item["part"] == "signal" and item["normal"] == [1, 0, 0]
    side = marker(page)
    assert_hidden_flags(page, False)
    turn(page, 105)  # Return to the front of the shield.
    assert_hidden_flags(page, True)
    page.mouse.click(370, 435)  # Exposed shield face to the left of the signal pin.
    submit(page, "Lower the top of this shield.")
    assert run("pins", base["revision"])["pins"][1]["part"] == "shield"
    assert_hidden_flags(page, True, False)
    page.mouse.move(50, 100)
    page.screenshot(path=shot("hidden"))
    select_text(page, "article p")
    select_text(page, "article .spot")
    wheel_while_pressed(page, (410, 430))  # Bare shield between the two pins.
    wheel_while_pressed(page, marker(page))  # Hidden signal pin.
    print("text and coordinate selection, wheel during surface and pin presses passed")
    turn(page, -105)  # Expose the signal again.
    assert_hidden_flags(page, False, True)
    assert math.dist(side, marker(page)) < 1
    turn(page, 335)  # See the signal from its unmarked side.
    assert_hidden_flags(page, True, True)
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
    turn(page, 335)  # Same reverse view after the signal grows.
    assert_hidden_flags(page, True, True)
    mobile = open_phone(browser, both, errors)
    mobile.wait_for_timeout(300)  # Let the Notes button's tap highlight fade.
    grown_views(mobile, shot, touch=True)
    mobile.close()
    print("grown signal · hidden behind shield, visible from saved side, hidden from opposite side")

    compare(grown.replace("part signal=", "part replacement="))
    page.locator("article p").first.click()
    assert_hidden_flags(page, True, True)
    print("renamed part over the old spot · hidden")

    compare(SIGNAL.replace("[-1,1.5,-0.25]", "[-2.8,0,-0.25]"))
    assert_hidden_flags(page, True, False)
    turn(page, -105)  # Look at the empty spot the signal left behind.
    assert_hidden_flags(page, False, True)
    print("moved signal · old spot hidden behind shield, visible in open air")

    both = compare(SIGNAL.split("part shield")[0])
    assert_hidden_flags(page, False, False)
    front = marker(page)
    page.locator("#before").click()
    assert_hidden_flags(page, True, False)
    assert marker(page) == front
    page.locator("article p").first.click()
    assert math.dist(side, marker(page)) < 1
    wheel(page)
    page.locator("#after").click()
    assert math.dist(side, marker(page)) < 2
    page.locator(".spot").first.click()
    page.mouse.move(*side)
    frame(page)
    assert page.locator("#info").is_hidden()
    wheel(page, empty=True)
    phone(browser, both, shot("phone"), errors, signal=True)
    print("shield, opposite face, exposed air, mouse and touch recall passed")

    # Pin the far inner wall of the slot. Lower the eye until the near wall
    # blocks it, while the pinned face still points toward the viewer.
    visit(page, run("review", base["revision"]))
    page.locator("article p").first.click()
    page.mouse.click(478, 586)  # Far inside wall of the slot at x=1.2.
    submit(page, "Round the inside of this slot.")
    wall = run("pins", base["revision"])["pins"][-1]
    verify(store, base, wall)
    assert wall["part"] == "base" and wall["normal"] == [1, 0, 0]
    assert math.isclose(wall["point"][0], 1.2, abs_tol=1e-6)
    assert_hidden_flags(page, False, True, False)
    turn(page, 0, -55)  # Lower the camera behind the slot rim.
    assert_hidden_flags(page, False, True, True)
    compare(grown)
    page.locator("article p").last.click()
    assert_hidden_flags(page, False, True, False)
    turn(page, 0, -55)  # Repeat through the same rim on After.
    assert_hidden_flags(page, False, True, True)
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
    if script.stem in COMPARISONS:
        changed = store.parent / "changed.mw"
        changed.write_text(COMPARISONS[script.stem][1])
        after = run("run", changed, "--parent", base["revision"])
        before = run("review", after["revision"], "--before", base["revision"])
    elif measure and script == args.large:
        before = measure_command([command[0], "review", base["revision"], *command[1:]],
                                 store / "review.json", "prepare model and start server")
    else:
        before = run("review", base["revision"])
    try:
        visit(page, before)
        if measure == "memory":
            if args.measure_only:
                renderer = page.evaluate("""() => {
                    const gl = document.getElementById("view").getContext("webgl2");
                    const ext = gl.getExtension("WEBGL_debug_renderer_info");
                    return ext && gl.getParameter(ext.UNMASKED_RENDERER_WEBGL);
                }""")
                print(f"WebGL renderer · {renderer}")
            return
        if measure:
            large = script == args.large
            if large:
                assert base["parts"]["p0"]["measurements"]["face_count"] == 516096
            ten_pins(page, store, [command[0], "pins", base["revision"], *command[1:]],
                     base, args.output, large)
            if args.measure_only:
                measure_turns(page)
            else:
                time_turn(page)
                if large:
                    page.locator("#reset").click()
                    inspect_detail(page)
            return
        if script.stem == "disk":
            return outline_check(page, shot, args.angle)
        if script.stem == "pocket":
            return pocket_check(page, shot)
        if script.stem == "detail":
            detail_check(page, run, store, after, shot, mobile=False)
            for remaining in (2, 1, 0):
                page.locator(".remove").first.click()
                page.locator("article").nth(remaining).wait_for(state="detached")
            mobile = open_phone(browser, before, errors, panel=False)
            detail_check(mobile, run, store, after, shot, mobile=True)
            mobile.close()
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
        assert_hidden_flags(page, False)
        original = marker(page)
        inspect_detail(page)
        turn(page, 180, -90)  # The fitted view still turns around the model center.
        assert math.dist(original, marker(page)) > 5
        page.locator("article p").click()
        assert math.dist(original, marker(page)) < 1
        assert_hidden_flags(page, False)
        if script.stem == "echo":
            turn(page, 0, -210)  # Expose the underside of the membrane.
            assert_hidden_flags(page, True)
            assert page.locator("#editor").is_hidden()
            pin(page, "membrane")
            submit(page, "Check the underside too.")
            verify(store, base, run("pins", base["revision"])["pins"][1])
            assert_hidden_flags(page, True, False)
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
        assert_hidden_flags(page, *expected)
        page.screenshot(path=shot("before"))
        page.locator("#after").click()
        assert_hidden_flags(page, *expected)
        turn(page, 125, -60)  # Answer from a different view than the note's.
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
        turn(page, 125, -60)  # Check that Remove leaves this oblique view alone.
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


def outline_check(page, shot, angle):
    # The disk stays put while the plate below it moves up to touch it.
    # The change in distance must not punch holes along the disk's edge.
    box = page.locator("#view").bounding_box()
    center = (box["width"]/2, box["y"] + box["height"]/2)
    outline, contact = [], []
    for step in range(9):
        if step:
            page.mouse.move(*center)
            page.mouse.wheel(0, -380 if step < 8 else -6000)
            frame(page)
        if step in (0, 4, 8):
            page.screenshot(clip=box, path=shot(f"outline-{step}"))
        samples, changed, moved = page.evaluate("""() => {
            const gl = document.getElementById("view").getContext("webgl2");
            const {width, height} = gl.canvas;
            function read(version) {
                document.getElementById(version).click();
                const pixels = new Uint8Array(width*height*4);
                gl.readPixels(0,0,width,height,gl.RGBA,gl.UNSIGNED_BYTE,pixels);
                return pixels;
            }
            // Only this fixture has a known front-only reference. Compare
            // every pixel of the separated disk, including the silhouette.
            const actual = read("before");
            let expected;
            try {
                gl.enable(gl.CULL_FACE);
                expected = read("before");
            } finally {
                gl.disable(gl.CULL_FACE);
            }
            const touching = read("after");
            if (gl.getError() || !actual.some(v => v)) throw Error("No valid outline image");
            function different(other,i) {
                return Math.abs(other[i]-actual[i]) > 10 ||
                    Math.abs(other[i+1]-actual[i+1]) > 10 ||
                    Math.abs(other[i+2]-actual[i+2]) > 10;
            }
            let changed = 0, moved = 0;
            for (let i = 0; i < actual.length; i += 4) {
                if (different(expected,i)) changed++;
            }
            for (let y = 0; y < 256; y++) {
                const start = (Math.floor(height/2)-128+y)*width + Math.floor(width/2)-128;
                for (let x = 0; x < 256; x++) {
                    if (different(touching,4*(start+x))) moved++;
                }
            }
            return [gl.getParameter(gl.SAMPLES), changed, moved];
        }""")
        assert samples > 1, "outline check requires multisampling"
        outline.append(changed)
        # From here on the uniform plate fills the central 256 px square
        # in both versions. Only the plate's outer boundary should move.
        if step >= 2:
            contact.append(moved)
    print(f"outline · {samples} samples · front-only differences from fit to stop {outline}")
    print(f"outline · differences moving the plate behind the disk from step 2 {contact}")
    # SwiftShader can show a faint fringe. Limit its total area to 0.2% of
    # the canvas. The independent contact check is strict on both backends.
    assert max(outline) <= (4 if angle == "d3d11" else .002*box["width"]*box["height"]), outline
    assert max(contact) <= 8, contact


def pocket_check(page, shot):
    # The deep pocket breaks through the bottom. Its walls and floor must
    # cover the same pixels as an ordinary protrusion when viewed from below.
    turn(page, 0, -120)
    counts = []
    for side in range(5):
        if side:
            turn(page, 175 if side < 4 else 0, 0 if side < 4 else -120)
        tested, changed = page.evaluate("""() => {
            const gl = document.getElementById("view").getContext("webgl2");
            const {width, height} = gl.canvas;
            function read(version) {
                document.getElementById(version).click();
                const pixels = new Uint8Array(width*height*4);
                gl.readPixels(0,0,width,height,gl.RGBA,gl.UNSIGNED_BYTE,pixels);
                return pixels;
            }
            const expected = read("before"), actual = read("after");
            if (gl.getError() || !expected.some(v => v)) throw Error("No valid block image");
            // Shared and crossing edges can antialias differently. Inside
            // each flat patch require the color of the same exterior face.
            const colors = new Uint32Array(expected.buffer);
            let tested = 0, wrong = 0;
            for (let i = 4*(width+1); i < actual.length-4*(width+1); i += 4) {
                if (expected[i+3] !== 255) continue;
                let edge = false;
                for (let y = -1; y <= 1; y++) for (let x = -1; x <= 1; x++) {
                    if (colors[i/4+y*width+x] !== colors[i/4]) edge = true;
                }
                if (edge) continue;
                tested++;
                if (actual[i+3] !== 255 || Math.abs(expected[i]-actual[i]) > 10 ||
                    Math.abs(expected[i+1]-actual[i+1]) > 10 ||
                    Math.abs(expected[i+2]-actual[i+2]) > 10) wrong++;
            }
            return [tested, wrong];
        }""")
        assert tested > 10000, tested
        counts.append(changed)
        page.screenshot(clip=page.locator("#view").bounding_box(), path=shot(f"below-{side}"))
    print(f"pocket · mismatched pixels from four sides and below {counts}")
    assert not any(counts), counts


def check_stud_foot(page, camera, crop, png):
    # Project the two exposed bottom edges independently from the stored camera.
    # Work in device pixels so the high-DPI phone check sees individual samples.
    eye, up = camera["eye"], camera["up"]
    length = math.dist(eye, camera["target"])
    back = [(e-t)/length for e, t in zip(eye, camera["target"])]
    right = [up[i-2]*back[i-1] - up[i-1]*back[i-2] for i in range(3)]
    w, h = camera["size"]
    box = page.locator("#view").bounding_box()
    cx = w/2 + (box["x"]-crop["x"])*w/box["width"]
    cy = h/2 + (box["y"]-crop["y"])*h/box["height"]
    focal = h/(2*math.tan(math.radians(camera["vertical_fov_degrees"])/2))

    def project(x, y):
        offset = [x-eye[0], y-eye[1], 6-eye[2]]
        def along(axis):
            return sum(a*b for a, b in zip(offset, axis))
        scale = focal / -along(back)
        return cx + scale*along(right), cy - scale*along(up)

    # Decode the screenshot in Edge. Blue exceeds green on the blue base,
    # while the two dark green walls of the stud have green above blue.
    base = page.evaluate("""async encoded => {
        const image = new Image();
        image.src = "data:image/png;base64," + encoded;
        await image.decode();
        const canvas = document.createElement("canvas");
        canvas.width = image.width;
        canvas.height = image.height;
        const ctx = canvas.getContext("2d");
        ctx.drawImage(image, 0, 0);
        const {data,width,height} = ctx.getImageData(0,0,image.width,image.height);
        return Array.from({length:height}, (_,y) => Array.from({length:width}, (_,x) => {
            const i = 4*(y*width+x);
            return data[i+2] > data[i+1]+12;
        }));
    }""", base64.b64encode(png).decode())
    corners = [project(1.5, -12.5), project(2.5, -12.5), project(2.5, -11.5)]
    wrong = tested = 0
    for (x0, y0), (x1, y1) in zip(corners, corners[1:]):
        slope = (y1-y0)/(x1-x0)
        for x in range(math.ceil(x0+2), math.floor(x1-2)):
            edge = y0 + (x+.5-x0)*slope
            for y, row in enumerate(base):
                distance = (y+.5-edge)/math.hypot(1, slope)
                if 1 < abs(distance) <= 4:
                    tested += 1
                    wrong += row[x] != (distance > 0)
    print(f"stud foot · {wrong}/{tested} wrong pixels beyond one pixel of the edge")
    assert tested > 50 and wrong == 0, (wrong, tested, corners)


def detail_check(page, run, store, revision, shot, mobile):
    touch = touch_input(page) if mobile else None
    facets = page.get_by_role("button", name="Facets")
    stud = (181, 487) if mobile else (418, 515)
    ball = (139, 421) if mobile else (329, 368)
    flat = (205, 475) if mobile else (454, 490)

    def activate(control):
        if mobile:
            control.tap()
            page.wait_for_timeout(300)  # Wait out the tap highlight.
        else:
            control.click()
        frame(page)

    def photo(name):
        page.screenshot(path=shot(name + ("-phone" if mobile else "")), scale="css")

    def patch(point):
        x, y = point
        return page.screenshot(clip={"x": x-8, "y": y-8, "width": 16, "height": 16}, scale="css")

    def enlarge(point, scale, track=False):
        drift = 0
        x, y = point
        if touch:
            touch("touchStart", [(x-24, y), (x+24, y)])
            for spread in (36, 48, 24*scale):
                touch("touchMove", [(x-spread, y), (x+spread, y)])
                frame(page)
                if track:
                    drift = max(drift, math.dist(marker(page), point))
            touch("touchEnd", [])
        else:
            page.mouse.move(x, y)
            page.mouse.wheel(0, -math.log(scale)/.0015)
        frame(page)
        return max(drift, math.dist(marker(page), point)) if track else 0

    def drag():
        if touch:
            touch("touchStart", [(90, 310)])
            touch("touchMove", [(125, 324)])
            touch("touchMove", [(150, 334)])
            page.wait_for_timeout(150)
            touch("touchEnd", [])
            frame(page)
        else:
            turn(page, 60, 24)

    def tap_stud(point):
        if mobile:
            page.touchscreen.tap(*point)
        else:
            page.mouse.click(*point)
        assert page.locator("#part").inner_text().startswith("stud ")

    def mark(point, note):
        tap_stud(point)
        submit(page, note)
        if mobile:
            activate(page.locator("#close"))
        frame(page)

    assert facets.get_attribute("aria-pressed") == "false"
    photo("box")
    face, curved = patch(flat), patch(ball)
    activate(facets)
    assert facets.get_attribute("aria-pressed") == "true"
    assert patch(ball) != curved and patch(flat) == face
    for version in ("before", "after"):
        activate(page.locator("#" + version))
        assert facets.get_attribute("aria-pressed") == "true"
    facets.press("Space")
    frame(page)
    assert facets.get_attribute("aria-pressed") == "false" and patch(ball) == curved
    enlarge(ball, 3)
    evidence = []
    for mode in ("smooth", "facets"):
        photo(mode)
        if not mobile:
            # Same triangle and camera, different picture in the saved evidence.
            page.mouse.click(*ball)
            submit(page, "Check this curve.")
            pin, = run("pins", revision["revision"])["pins"]
            verify(store, revision, pin)
            assert pin["part"] == "ball"
            evidence.append((pin, (store / pin["picture"]).read_bytes()))
            page.locator(".remove").click()
            page.locator("article").wait_for(state="detached")
        activate(facets)
    if evidence:
        (smooth, a), (flat_pin, b) = evidence
        assert a != b
        for key in ("camera", "point", "normal"):
            assert smooth[key] == flat_pin[key]
    activate(page.locator("#reset"))

    # A 1 mm stud on a 100 mm base. The first pin tracks the same point
    # through the entire approach. A second pin detects motion at the stop.
    if mobile:
        enlarge(stud, 4)
        enlarge(stud, 2.5)
    else:
        enlarge(stud, 4)
    photo("foot")
    crop = {"x": stud[0]-40, "y": stud[1]-30, "width": 80, "height": 80}
    png = page.screenshot(clip=crop, path=shot("foot-crop-phone" if mobile else "foot-crop"))
    mark(stud, "Check the stud.")
    first, = run("pins", revision["revision"])["pins"]
    check_stud_foot(page, first["camera"], crop, png)
    activate(page.locator("#reset"))
    assert math.dist(marker(page), stud) < 1
    worst = 0
    for i in range(6 if mobile else 21):
        drift = enlarge(stud, 4.5 if mobile else math.exp(.35), track=True)
        assert drift <= 2, (i, marker(page), stud)
        worst = max(drift, worst)
        if i == (2 if mobile else 11):
            photo("close")
            # Hit opposite sides more than half a canvas width apart.
            for point in ([(58, 500), (338, 500)] if mobile else [(160, 270), (620, 270)]):
                tap_stud(point)
                activate(page.locator("#cancel"))
    x, y = stud
    mark((x+80, y), "Check the finish up close.")
    first, close = run("pins", revision["revision"])["pins"]
    verify(store, revision, close)
    assert first["normal"] == close["normal"] == ([0, 0, 1] if mobile else [0, -1, 0])
    camera = close["camera"]
    depth = math.dist(camera["eye"], camera["target"])
    assert math.isclose(depth, math.hypot(100, 42, 42)/512, rel_tol=1e-6), depth
    saved = [marker(page, i) for i in range(2)]
    for _ in range(2):
        enlarge(stud, 3)
        assert all(math.dist(marker(page, i), p) < .1 for i, p in enumerate(saved))
    drag()
    assert math.dist(marker(page), stud) < 2
    assert math.dist(marker(page, 1), saved[1]) > 2
    activate(page.locator("#reset"))
    drag()
    assert math.dist(marker(page), stud) > 5
    if mobile:
        activate(page.locator("#toggle"))
    activate(page.locator("article p").last)
    if mobile:
        activate(page.locator("#close"))
    assert all(math.dist(marker(page, i), p) < .1 for i, p in enumerate(saved))
    assert_hidden_flags(page, False, False)
    mark((x-70, y), "Check from the recalled view.")
    recalled = run("pins", revision["revision"])["pins"][-1]["camera"]
    for key in ("eye", "up"):
        assert math.dist(camera[key], recalled[key]) < 1e-9
    print(f"{'pinch' if mobile else 'wheel'} · max drift {worst:.2f} CSS px · stop {depth:.5g} mm"
          " · orbit, reset, close recall and Facets passed")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("mw", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--large", type=Path)
    parser.add_argument("--measure-only", action="store_true",
                        help="measure the gauge and Benchmark One without running feature checks")
    parser.add_argument("--angle", choices=["swiftshader", "d3d11"], default="swiftshader")
    args = parser.parse_args()
    if args.measure_only and not args.large:
        parser.error("--measure-only requires --large <benchmark-one.mw>")
    args.output.mkdir(exist_ok=True, parents=True)
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel="msedge", args=["--use-angle=" + args.angle])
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
        if not args.measure_only:
            extra = {name: before for name, (before, _) in COMPARISONS.items()}
            extra["signal"] = SIGNAL
            for name in [*extra, *EDITS]:
                with tempfile.TemporaryDirectory(dir=args.output) as tmp:
                    script = ROOT / "examples" / f"{name}.mw"
                    if name in extra:
                        script = Path(tmp) / f"{name}.mw"
                        script.write_text(extra[name])
                    drive(args, browser, page, script, Path(tmp) / "store", errors=errors)
        browser.close()
        assert not errors, errors
        print("No page or console errors.")


if __name__ == "__main__":
    main()

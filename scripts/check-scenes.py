#!/usr/bin/env python3
"""Exercise the actual renderer, accessibility tree and bundled search replay offline."""

import argparse
import json
import os
from pathlib import Path
import struct
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
DEFAULT = ROOT / "target" / "debug" / ("produktive.exe" if os.name == "nt" else "produktive")


def walk(node):
    yield node
    for child in node.get("children", ()):
        yield from walk(child)


def check(condition, message):
    if not condition:
        raise AssertionError(message)


def verify(binary, folder, all_scenes):
    folder.mkdir(parents=True, exist_ok=True)
    count = 0
    env = dict(os.environ, PRODUKTIVE_DEMO="1", PRODUKTIVE_NO_UPDATE="1")
    env.pop("NOTION_TOKEN", None)

    def invoke(*args):
        run = subprocess.run(
            [binary, *args], env=env, cwd=ROOT, timeout=60,
            capture_output=True, text=True,
        )
        if run.returncode:
            raise RuntimeError(f"{run.args} failed\n{run.stderr}")
        return run.stdout

    def render(scene, size=(720, 480), scale=1, mark=None, replay=None):
        nonlocal count
        count += 1
        width, height = size
        label = f"{scene}-{width}x{height}-{scale}"
        png = folder / f"{label}.png"
        tree = folder / f"{label}.json"
        if replay:
            source = ["--script", replay, "--at", "mark:menu"]
        elif mark:
            if scene.startswith("tip-"):
                script = "toolbar-hints"
            elif scene.startswith("pick-icons-"):
                script = "icon-styles"
            else:
                script = "search-open"
            source = ["--script", f"scripts/{script}.json", "--at", f"mark:{mark}"]
        else:
            source = [] if scene == "signed-out" else ["--scene", scene]
        invoke(*source, "--size", f"{width}x{height}", "--theme",
               "dark" if width == 720 else "light", "--scale", "1",
               "--text-scale", str(scale), "--snap", png, "--tree", tree)
        data = json.loads(tree.read_text(encoding="utf-8"))
        check(data["viewport"] == [width, height], f"{label} viewport")
        check(not data["warnings"], f"{label} {data['warnings']}")
        with png.open("rb") as image:
            header = image.read(24)
        check(header.startswith(b"\x89PNG\r\n\x1a\n"), f"{label} missing PNG")
        check(struct.unpack(">II", header[16:24]) == size, f"{label} image dimensions")
        nodes = {e["key"]: e for e in walk(data["accessibility"]) if e.get("key")}
        rows = data["elements"]
        paths = {e["path"]: e for e in rows}
        boxes = {e["key"]: e["rect"] for e in rows if e.get("key")}

        def edge(key):
            x, _, w, _ = boxes[key]
            return x + w

        def aligned(a, b):
            check(abs(a - b) <= 1, f"{label} misaligned edges {a} and {b}")

        def visible(key):
            x, y, w, h = nodes[key]["bounds"]
            check(w > 0 and h > 0 and min(x, y) >= 0 and x + w <= width and y + h <= height,
                  f"{label} {key} outside the window at {(x, y, w, h)}")

        if scene.startswith("local-"):
            check(not {"login", "nav-home", "connect-token"}.intersection(boxes),
                  f"{label} remote or sample workspace behind local content")
            if scene == "local-settings":
                for field in ("set-icloud", "local-show", "set-connect", "settings-done"):
                    visible(field)
                check(nodes["set-icloud"]["role"] == "switch" and "unchecked" in nodes["set-icloud"]["states"],
                      f"{label} cloud sync must be opt-in")
            else:
                visible("local-new-page")
                visible("local-new-database")
                if scene=="local-empty":
                    check("local-empty" in boxes and "doc-title" not in boxes, f"{label} starter content")
                else:
                    visible("doc-title")
        if scene in ("database", "local-database"):
            for key in ("db-new", "filter-button", "sort-button"):
                visible(key)
            aligned(edge("db-bar"), edge("db-views"))
            if width == 1180 and scale == 1:
                aligned(edge("db-col-add"), edge("db-bar"))
        elif scene in ("menu", "workspace-menu", "page-menu", "nav-menu",
                       "block-menu", "turn-into", "view-picker", "code-menu", "filter-conditions",
                       "icons-outline", "icons-solid"):
            actions = [e for e in rows if e.get("role", "").startswith("menuitem")]
            check(bool(actions), f"{label} menu missing")
            for action in actions:
                if scene in ("code-menu", "filter-conditions"):
                    check(action["path"] + "/lead" not in paths, f"{label} decorated choice")
                    continue
                glyph = paths.get(action["path"] + "/icon")
                check(glyph is not None, f"{label} missing glyph on {action.get('key')}")
                x, y, _, height_px = action["rect"]
                left, top, _, h = glyph["rect"]
                aligned(left - x, 10)
                aligned(top + h / 2, y + height_px / 2)
            if scene == "code-menu":
                visible("lang-query")
                visible("lang-list")
                check("lang-rust" in boxes and "lang-yaml" in boxes, f"{label} list cut short")
        elif scene == "page":
            aligned(edge("nav-home"), edge("user"))
            aligned(edge("nav-home"), edge("workspace"))
            aligned(edge("doc-title"), edge("b-h-p1"))
        elif scene in ("row", "peek"):
            labels = [e for e in rows if e.get("key") == "property-label"]
            check(len(labels) == 4 and "property-icon" not in boxes, f"{label} property labels")
            for item in labels:
                aligned(item["rect"][0], labels[0]["rect"][0])
        elif scene == "gallery":
            check(boxes["tile-r1"][2] >= 180, f"{label} narrow cards")
            aligned(boxes["tile-r1"][2], boxes["tile-r2"][2])
        elif scene == "board":
            if width == 1180:
                aligned(edge("db-bar"), edge("lane-Done"))
            baseline = [e["rect"][1] for e in rows if e.get("key") == "lane-new"]
            aligned(min(baseline), max(baseline))
        elif scene == "calendar":
            for i in range(7):
                aligned(edge(f"weekday-{i}"), edge(f"day-{7 + i}"))
        elif scene == "block-comments":
            check(edge("comment-quote-text") <= edge("comment-quote") + 1,
                  f"{label} comment quote overflow")
        elif scene == "comments":
            check(nodes["doc-title"]["bounds"][2] >= 200, f"{label} narrow reading column")
            for key in ("comments-toggle", "new-tab", "comments-close", "comment-send"):
                visible(key)
        elif scene == "icon-picker":
            tabs = [k for k in nodes if k.startswith("icon-picker-category-")]
            check(len(tabs) == 9, f"{label} missing emoji categories")
            for key in tabs:
                visible(key)
        elif scene.startswith(("settings", "pick-icons-")):
            check("setting-icon" not in boxes, f"{label} decorative row icons")
            aligned(edge("settings-sidebar"), boxes["settings-detail"][0])
            aligned(boxes["settings-sidebar"][1], boxes["settings-detail"][1])
            visible("settings-done")
            visible("settings-search")
            for pane in ("all", "appearance", "pages", "startup", "updates", "workspace"):
                visible(f"settings-nav-{pane}")
            for item in rows:
                if item.get("key") == "setting-control":
                    x, _, w, _ = item["rect"]
                    aligned(x + w, edge("settings-detail") - 35)
            switches = [e for e in nodes.values() if e.get("role") == "switch"]
            if scene == "settings":
                check(len(switches) == 4, f"{label} missing a switch")
                if width == 1180 and scale == 1:
                    visible("set-connect")
            if scene == "settings-search":
                check("set-check" in nodes and "set-small" not in nodes, f"{label} search result")
            if scene in ("settings", "settings-appearance") or scene.startswith("pick-icons-"):
                styles = ("outline", "two-tone", "solid")
                check(nodes["set-icon-style"]["name"] == "Icon style", f"{label} missing icon style control")
                selected = [k for k in styles if "checked" in nodes[f"icon-style-{k}"]["states"]]
                check(selected == [mark or "two-tone"], f"{label} wrong selected icon style {selected}")
                for style in styles:
                    visible(f"icon-style-{style}")
            if scene == "settings-appearance":
                for key in ("theme-system", "theme-light", "theme-dark"):
                    aligned(boxes[key][2], boxes["theme-system"][2])
                    check(edge(key) <= edge("settings-detail"), f"{label} theme overflow")
            if scene == "settings-pages":
                check("page-sample" in boxes and "sample-body" in boxes, f"{label} preview missing")
            for switch in switches:
                check(switch.get("name") and {"checked", "unchecked"}.intersection(switch.get("states", ())),
                      f"{label} missing switch name or state on {switch['key']}")
        elif scene.startswith(("login", "connect")) or scene == "signed-out":
            if not scene.startswith("connect"):
                check("login" in boxes and not {"workspace", "nav-home", "doc-title", "new-tab"}.intersection(boxes),
                      f"{label} workspace behind signed-out form")
                aligned(boxes["connect-token"][0] + boxes["connect-token"][2] / 2, width / 2)
                check(nodes["login-title"]["name"] == "Welcome to Produktive", f"{label} wrong branding")
                if scene != "login-checking":
                    visible("login-local")
                    aligned(edge("login-local"), edge("connect-submit"))
                    aligned(boxes["login-local"][0], boxes["connect-submit"][0])
                if scene in ("login", "login-error", "signed-out"):
                    visible("connect-help")
            else:
                visible("connect-cancel")
            for key in ("connect-token", "connect-submit"):
                visible(key)
            aligned(boxes["connect-token"][0], boxes["connect-submit"][0])
            aligned(edge("connect-token"), edge("connect-submit"))
            if scene == "login-checking":
                visible("connect-cancel")
                for key in ("connect-token/input", "connect-submit"):
                    check(any(e["path"].endswith("/" + key) and e.get("disabled") for e in rows),
                          f"{label} {key} enabled during login")
            if scene == "login-help":
                check("connect-open" in boxes, f"{label} help missing")
            if scene.endswith("-error"):
                check("connect-error" in boxes, f"{label} error missing")
        elif scene.startswith("palette") or scene == "search-palette":
            dialog = boxes["palette-dialog"]
            bar, footer = boxes["palette-bar"], boxes["palette-foot"]
            aligned(dialog[1], bar[1])
            aligned(dialog[1] + dialog[3], footer[1] + footer[3])
            aligned(edge("palette-dialog"), edge("palette-bar"))
            aligned(edge("palette-dialog"), edge("palette-foot"))
            visible("palette-query")
        elif scene.startswith("tip-"):
            for name in ("new-tab", "comments"):
                prefix = "tip-" + name + "-tooltip/"
                body = next(e for e in rows if prefix in e["path"] and e["path"].endswith("shown/body"))
                check(body["opacity"] == (1 if name == mark else 0), f"{label} wrong active tooltip")
                if name == mark:
                    arrow = next(e for e in rows if prefix in e["path"] and e["path"].endswith("shown/arrow"))
                    button = boxes["comments-toggle" if name == "comments" else "new-tab"]
                    x, y, w, h = body["rect"]
                    check(y >= button[1] + button[3] and arrow["rect"][1] < y, f"{label} inverted arrow")
                    check(0 <= x and x + w <= width and y + h <= height, f"{label} clipped tooltip")
                    keys = [e.get("text") for e in rows if prefix in e["path"] and "/kbd/" in e["path"]]
                    if name == "comments":
                        check(any(key in ("⇧⌘M", "Ctrl+Shift+M") for key in keys), f"{label} wrong shortcut")
        elif scene in ("notice", "save-failed", "update-error", "update-ready",
                       "update-installing", "undo"):
            visible("toast-region")
            check(nodes["toast-region"]["name"] == "Notifications", f"{label} missing region name")
            key, role, action = {
                "notice": ("message", "alert", None),
                "save-failed": ("save-status", "alert", "Retry"),
                "update-error": ("update-status", "alert", "Try again"),
                "update-ready": ("update-restart", "status", "Restart"),
                "update-installing": ("update-installing", "status", None),
                "undo": ("undo-trash", "status", "Undo"),
            }[scene]
            visible(key)
            check(nodes[key]["role"] == role and nodes[key].get("name"), f"{label} missing announcement")
            if action:
                visible("action")
                check(nodes["action"]["name"] == action, f"{label} wrong primary action")
            if scene == "save-failed":
                visible("cancel")
                check(nodes["cancel"]["name"] == "Discard…", f"{label} discard action missing")
        elif scene in ("glass", "solid") and width != 720:
            fills = {e["key"]: e["fill"] for e in rows if e.get("key") in ("main-pane", "shell")}
            check(fills["main-pane"].lower() == "#ffffffff", f"{label} light page transparent")
            alpha = int(fills["shell"][-2:], 16)
            check(alpha >= 224 and (scene != "solid" or alpha == 255), f"{label} sidebar opacity {alpha}")
        elif scene == "save-quit":
            visible("save-stay")
            visible("save-leave")
        elif scene == "empty-workspace":
            visible("empty-reload")
        elif scene == "disconnect":
            for key in ("clear-downloads", "disconnect-confirm", "disconnect-cancel"):
                visible(key)
        elif scene == "peek-error":
            visible("peek-retry")
        elif scene == "reconnect":
            visible("nav-reconnect")
        elif scene == "database-more":
            visible("load-more")
        if mark == "end":
            check(any(e.get("key") == "doc-roadmap" for e in data["elements"]),
                  "Search opened the wrong page ID")
        return nodes

    standard = (1180, 760)
    scenes = invoke("--list-scenes").splitlines() if all_scenes else [
        "page", "comments", "icon-picker", "database", "settings", "save-failed", "save-quit"
    ]
    check(bool(scenes), "No scenes returned by Produktive")
    for name in scenes:
        render(name)
        render(name, standard)
        if all_scenes:
            render(name, standard, 1.5)
    before = render("page", (1024, 680))
    after = render("page", (1024, 680), 1.5)
    check(after["doc-title"]["bounds"][3] > before["doc-title"]["bounds"][3],
          "Text scale did not increase heading height")
    stress = ("local-empty","local-page","local-database","local-settings","comments", "block-comments", "icon-picker", "database", "settings",
              "view-picker", "page-menu", "board", "gallery", "calendar", "row", "peek",
              "code-menu", "filter-conditions", "palette", "login",
              "login-help", "login-error", "login-checking", "connect", "settings-appearance",
              "settings-pages", "settings-search", "save-failed", "notice", "update-error",
              "update-ready", "update-installing", "undo")
    for name in stress:
        render(name, scale=1.5)
    palette = render("search-palette", standard, mark="palette")
    check(palette["palette-query"]["value"] == "roadmap", "Search was not entered")
    check(palette["palette-roadmap"]["name"] == "Roadmap", "Result missing")
    end = render("search-end", standard, mark="end")
    check(end["doc-title"]["name"] == "Roadmap", "Search did not open Roadmap")
    for size in (standard, (720, 480)):
        render("signed-out", size)
    for mark in ("new-tab", "comments", "away"):
        for scale in (1, 1.5):
            render("tip-" + mark, scale=scale, mark=mark)
    for style in ("outline", "two-tone", "solid"):
        render("pick-icons-" + style, standard, mark=style)
    if all_scenes:
        menus = [folder / f"{name}-1180x760-1.png"
                 for name in ("page-menu", "icons-outline", "icons-solid")]
        check(len({p.read_bytes() for p in menus}) == len(menus), "Icon style did not change the menu")
        # A checked radio button alone misses stale artwork on controls whose
        # drawing was reused from the previous frame in optimized builds.
        events = json.loads((ROOT / "scripts/icon-styles.json").read_text(encoding="utf-8"))["events"]
        with tempfile.TemporaryDirectory(prefix="produktive-icons-") as directory:
            for style in ("outline", "solid", "two-tone"):
                end = next(i for i, event in enumerate(events)
                           if event["type"] == "mark" and event["name"] == style)
                at = events[end]["t"]
                steps = events[:end + 1] + [
                    {"t": at + .4, "type": "click", "key": "settings-done"},
                    {"t": at + 1, "type": "click", "key": "more"},
                    {"t": at + 1.6, "type": "move", "x": 1, "y": 1},
                    {"t": at + 2.6, "type": "mark", "name": "menu"},
                ]
                replay = Path(directory) / f"{style}.json"
                replay.write_text(json.dumps({"events": steps}), encoding="utf-8")
                fresh = "page-menu" if style == "two-tone" else f"icons-{style}"
                for size in (standard, (720, 480)):
                    render(f"switched-{style}", size, replay=replay)
                    suffix = f"-{size[0]}x{size[1]}-1.png"
                    changed = folder / f"switched-{style}{suffix}"
                    check(changed.read_bytes() == (folder / f"{fresh}{suffix}").read_bytes(),
                          f"Menu after selecting {style} differs from a fresh render at {size}")
    print(f"Passed {count} renders including startup, search, icon selection and toolbar hints.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=DEFAULT)
    parser.add_argument("--output", type=Path, help="Keep the PNG and JSON files in this folder.")
    parser.add_argument("--all", action="store_true", help="Render every bundled test scene.")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="produktive-scenes-") as scratch:
        verify(args.binary.resolve(), (args.output or Path(scratch)).resolve(), args.all)

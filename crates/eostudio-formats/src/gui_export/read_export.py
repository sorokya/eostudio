#!/usr/bin/env python3
"""Print the parts and click areas of one screen in an interface export (gui.json)."""
import json
import sys

CLICKABLE_KINDS = {"area", "button", "list", "edit", "toggle", "scrollbar", "slider"}
CLICK_FIELDS = ("action", "right_action", "double_action", "hint", "tooltip", "drag",
                "drop", "hit", "hover_hit", "hit_shape")


def main():
    if len(sys.argv) < 2:
        print("usage: read_export.py gui.json [screen]")
        return 1
    with open(sys.argv[1], encoding="utf-8") as handle:
        data = json.load(handle)
    screens = data["screens"]
    if len(sys.argv) < 3:
        for key in sorted(screens):
            print(f"{key:20s} {screens[key].get('name', '')}")
        return 0
    key = sys.argv[2]
    if key not in screens:
        print(f"unknown screen `{key}`")
        return 1
    screen = screens[key]
    origin0 = screen.get("rect", [0, 0, 0, 0])[:2]
    print(f"screen {key}: {screen.get('name', '')} at {screen.get('rect')}")
    origins = {}
    sprites = data.get("sprites", {})
    for element in screen.get("elements", []):
        origin = origins.get(element.get("parent"), origin0)
        rect = element.get("rect", [0, 0, 0, 0])
        absolute = [origin[0] + rect[0], origin[1] + rect[1], rect[2], rect[3]]
        origins[element["id"]] = absolute[:2]
        detail = " ".join(
            f"{field}={element[field]!r}"
            for field in ("text", "value", "sprite", "color", "special")
            if element.get(field) not in (None, "")
        )
        sprite = sprites.get(element.get("sprite"))
        if sprite and sprite.get("slices") is not None:
            detail = (detail + f" slices={sprite['slices']}").strip()
        if element.get("tile"):
            detail = (detail + " tile=True").strip()
        print(f"part  {element.get('id', ''):22s} {element.get('kind', ''):9s} "
              f"rect={absolute} {element.get('name', '')} {detail}".rstrip())
        clickable = element.get("kind") in CLICKABLE_KINDS or any(
            element.get(field) not in (None, [], "") for field in CLICK_FIELDS)
        if not clickable:
            continue
        hit = element.get("hit") or rect
        area = [origin[0] + hit[0], origin[1] + hit[1], hit[2], hit[3]]
        extra = []
        hover = element.get("hover_hit")
        if hover is not None:
            extra.append("hover=" + str([origin[0] + hover[0], origin[1] + hover[1],
                                         hover[2], hover[3]]))
        if element.get("hit_shape") is not None:
            extra.append("shape=" + str([[origin[0] + x, origin[1] + y]
                                         for x, y in element["hit_shape"]]))
        actions = " ".join(
            f"{field}={element[field]}" for field in CLICK_FIELDS[:7]
            if element.get(field) not in (None, [], ""))
        print(f"click {element.get('id', ''):22s} area={area} {actions} "
              f"{' '.join(extra)}".rstrip())
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

#!/usr/bin/env python3
"""Minimal standard-library XML consumer for an EO Studio GUI export."""
import copy
import json
import sys
import xml.etree.ElementTree as ET
from pathlib import Path


def node_value(node):
    kind = node.get("t")
    if kind == "s":
        return node.text or ""
    if kind == "n":
        return int((node.text or "0").strip())
    if kind == "b":
        return (node.text or "").strip() == "true"
    if kind == "z":
        return None
    if kind == "a":
        return [node_value(child) for child in node]
    if kind == "o":
        out = {}
        for child in node:
            key = child.get("name") if child.tag == "entry" else child.tag
            out[key] = node_value(child)
        return out
    raise ValueError(f"element <{node.tag}> has unknown value type {kind!r}")


def root_object(root):
    out = {}
    for child in root:
        key = child.get("name") if child.tag == "entry" else child.tag
        out[key] = node_value(child)
    return out


def load_export(folder):
    folder = Path(folder)
    shared = root_object(ET.parse(folder / "gui/shared.xml").getroot())
    screens = {}
    for path in sorted((folder / "gui").glob("*.xml")):
        if path.name == "shared.xml":
            continue
        root = ET.parse(path).getroot()
        if root.tag != "screen":
            continue
        screen = root_object(root)
        screens[screen["key"]] = screen
    shared["screens"] = screens
    return shared


def default_value(defn):
    if defn.get("sample") is not None:
        return copy.deepcopy(defn["sample"])
    kind = defn.get("type")
    if kind == "number":
        return 0
    if kind == "flag":
        return False
    if kind == "graphic":
        choices = defn.get("choices") or []
        return choices[0] if choices else 0
    if kind == "figure":
        return {}
    if kind == "list":
        return []
    return ""


def initial_values(shared, screen, preview):
    state = {key: default_value(defn) for key, defn in shared["values"].items()}
    if preview:
        for key, value in (preview.get("values") or {}).items():
            state[key] = copy.deepcopy(value)
    return state


def number_of(value):
    if isinstance(value, dict) and "value" in value:
        return None
    if isinstance(value, bool):
        return 1 if value else 0
    if isinstance(value, (int, float)):
        return int(value)
    if isinstance(value, str):
        try:
            return int(value.strip())
        except ValueError:
            return None
    return None


def lookup(key, shared, screen, state, item):
    if key.startswith("item.") and item is not None:
        if key in item:
            return item[key]
        short = key[5:]
        if short in item:
            return item[short]
    if key == screen["key"] + ".page":
        value = state.get(key)
        if isinstance(value, str) and value:
            return value
        pages = screen.get("pages") or []
        return pages[0] if pages else None
    if key == screen["key"] + ".scroll":
        return state.get(key, 0)
    if key in state:
        return state[key]
    defn = shared["values"].get(key)
    if defn is not None:
        return default_value(defn)
    return None


def number_lookup(key, shared, screen, state, item):
    return number_of(lookup(key, shared, screen, state, item))


def operand_value(operand, shared, screen, state, item):
    if isinstance(operand, dict) and "value" in operand:
        return lookup(operand["value"], shared, screen, state, item)
    return operand


def equals(left, right):
    if isinstance(left, bool) or isinstance(right, bool):
        return left is right
    if isinstance(left, (int, float)) or isinstance(right, (int, float)):
        if isinstance(left, str):
            left = number_of(left)
        if isinstance(right, str):
            right = number_of(right)
        return left == right
    if left is None:
        return right in (None, "")
    if right is None:
        return left in (None, "")
    return left == right


def condition_holds(test, shared, screen, state, item):
    if "all" in test:
        return all(condition_holds(x, shared, screen, state, item) for x in test["all"])
    if "any" in test:
        return any(condition_holds(x, shared, screen, state, item) for x in test["any"])
    left = lookup(test["value"], shared, screen, state, item)
    if "is" in test:
        return equals(left, operand_value(test["is"], shared, screen, state, item))
    if "not" in test:
        return not equals(left, operand_value(test["not"], shared, screen, state, item))
    if "more_than" in test:
        l = number_of(left)
        r = number_of(operand_value(test["more_than"], shared, screen, state, item))
        return l is not None and r is not None and l > r
    if "less_than" in test:
        l = number_of(left)
        r = number_of(operand_value(test["less_than"], shared, screen, state, item))
        return l is not None and r is not None and l < r
    if "empty" in test:
        empty = left is None or left == "" or left == [] or left == {}
        return empty == bool(test["empty"])
    return False


def conditions_hold(tests, shared, screen, state, item):
    return all(condition_holds(test, shared, screen, state, item) for test in (tests or []))


def number_ref(ref, shared, screen, state, item):
    if isinstance(ref, (int, float)):
        return int(ref)
    if isinstance(ref, dict) and "value" in ref:
        return number_lookup(ref["value"], shared, screen, state, item)
    return None


def resolve_element(element, shared, screen, state, item):
    if not conditions_hold(element.get("when"), shared, screen, state, item):
        return None
    resolved = copy.deepcopy(element)
    for case in element.get("cases") or []:
        if conditions_hold(case.get("when"), shared, screen, state, item):
            for key, value in (case.get("fields") or {}).items():
                resolved[key] = copy.deepcopy(value)
            break
    if resolved.get("hidden"):
        return None
    if resolved.get("width") is not None:
        value = number_ref(resolved["width"], shared, screen, state, item)
        if value is not None:
            resolved["rect"][2] = value
    if resolved.get("height") is not None:
        value = number_ref(resolved["height"], shared, screen, state, item)
        if value is not None:
            resolved["rect"][3] = value
    return resolved


def shift_offset(element, shared, screen, state, item):
    x = 0
    y = 0
    for rule in element.get("shift") or []:
        value = number_lookup(rule["value"], shared, screen, state, item)
        if value is None:
            value = rule["from"]
        x += (value - rule["from"]) * rule["x"]
        y += (value - rule["from"]) * rule["y"]
    return x, y


DRAW_KINDS = {"fill", "image", "button", "toggle", "label", "edit", "picture", "bar", "figure", "special"}


def draw_rects(shared, key):
    screen = shared["screens"][key]
    previews = screen.get("previews") or []
    preview = next((p for p in previews if p.get("main")), previews[0] if previews else None)
    state = initial_values(shared, screen, preview)
    open_screens = (preview.get("open") if preview else None) or screen.get("behind") or []
    open_screens = [s for s in open_screens if s in shared["screens"]]
    if key not in open_screens:
        open_screens.append(key)
    root_origin = screen["rect"][:2]
    origins = {}
    list_ids = {el["id"] for el in screen.get("elements", []) if el.get("kind") == "list"}
    rects = []
    for element in screen.get("elements", []):
        if element.get("parent") in list_ids:
            continue
        resolved = resolve_element(element, shared, screen, state, None)
        if resolved is None:
            continue
        parent = resolved.get("parent")
        origin = origins.get(parent, root_origin)
        sx, sy = shift_offset(resolved, shared, screen, state, None)
        x = origin[0] + resolved["rect"][0] + sx
        y = origin[1] + resolved["rect"][1] + sy
        origins[resolved["id"]] = (x, y)
        if resolved.get("kind") in DRAW_KINDS:
            rects.append([x, y, resolved["rect"][2], resolved["rect"][3]])
    return {
        "screen": key,
        "preview": preview.get("name") if preview else None,
        "open": open_screens,
        "rects": rects,
    }


def main():
    if len(sys.argv) < 3:
        return 1
    mode = sys.argv[1]
    folder = sys.argv[2]
    data = load_export(folder)
    if mode == "parse":
        json.dump(data, sys.stdout, ensure_ascii=False)
        return 0
    if mode == "main-draw":
        if len(sys.argv) < 4:
            return 1
        json.dump(draw_rects(data, sys.argv[3]), sys.stdout)
        return 0
    return 1


if __name__ == "__main__":
    raise SystemExit(main())

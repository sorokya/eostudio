#!/usr/bin/env python3
"""Minimal standard-library XML consumer for an EO Studio GUI export."""
import copy
import json
import math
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


def is_number(value):
    return isinstance(value, int) and not isinstance(value, bool)


def as_text(value):
    return value if isinstance(value, str) else None


def as_number(value):
    return value if is_number(value) else None


def default_value(defn):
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


def initial_value(defn):
    sample = defn.get("sample")
    return copy.deepcopy(sample) if sample is not None else default_value(defn)


def trunc_div(left, right):
    if right == 0:
        return 0
    quotient = abs(left) // abs(right)
    return -quotient if (left < 0) != (right < 0) else quotient


class Context:
    def __init__(self, shared, screen, state, item=None):
        self.shared = shared
        self.screen = screen
        self.state = state
        self.item = item

    def with_item(self, item):
        return Context(self.shared, self.screen, self.state, item)

    def is_hovered(self, ident):
        if self.state.get("hovered") == ident:
            return True
        for hover in self.state.get("hovers") or []:
            if hover == ident:
                return True
            if isinstance(hover, str) and hover.startswith(ident):
                rest = hover[len(ident):]
                if rest.startswith("#") or rest.startswith(":"):
                    return True
        return False

    def is_hovered_exact(self, ident):
        return self.state.get("hovered") == ident or ident in (
            self.state.get("hovers") or []
        )

    def lookup(self, key):
        if key.startswith("item.") and self.item is not None:
            if key in self.item:
                return copy.deepcopy(self.item[key])
            short = key[len("item."):]
            if short in self.item:
                return copy.deepcopy(self.item[short])
            if key == "item.hovered":
                return False
            if key == "item.selected":
                return False
        if key == self.screen["key"] + ".page":
            value = self.state["values"].get(key)
            if isinstance(value, str) and value:
                return value
            pages = self.screen.get("pages") or []
            return pages[0] if pages else None
        if key == self.screen["key"] + ".scroll":
            if key in self.state["values"]:
                return copy.deepcopy(self.state["values"][key])
            return 0
        if key in self.state["values"]:
            return copy.deepcopy(self.state["values"][key])
        search_end = len(key)
        while True:
            dot = key.rfind(".", 0, search_end)
            if dot < 0:
                break
            prefix = key[:dot]
            field = key[dot + 1:]
            value = self.state["values"].get(prefix)
            if isinstance(value, dict):
                if key in value:
                    return copy.deepcopy(value[key])
                if field in value:
                    return copy.deepcopy(value[field])
                if "item." + field in value:
                    return copy.deepcopy(value["item." + field])
            search_end = dot
        defn = self.shared["values"].get(key)
        if defn is not None:
            return initial_value(defn)
        return None

    def lookup_text(self, key):
        value = self.lookup(key)
        if isinstance(value, str):
            return value
        if is_number(value):
            return str(value)
        if isinstance(value, bool):
            return "true" if value else "false"
        return ""

    def lookup_number(self, key):
        value = self.lookup(key)
        if is_number(value):
            return value
        if isinstance(value, str):
            try:
                return int(value.strip())
            except ValueError:
                return None
        if isinstance(value, bool):
            return 1 if value else 0
        return None

    def render(self, template):
        parts = []
        literal = []
        i = 0
        while i < len(template):
            ch = template[i]
            i += 1
            if ch == "{":
                if i < len(template) and template[i] == "{":
                    i += 1
                    literal.append("{")
                    continue
                if literal:
                    parts.append(("lit", "".join(literal)))
                    literal = []
                inner = []
                closed = False
                while i < len(template):
                    next_ch = template[i]
                    i += 1
                    if next_ch == "}":
                        closed = True
                        break
                    inner.append(next_ch)
                if not closed:
                    return template
                inner = "".join(inner)
                if not inner:
                    return template
                if inner.startswith("text:"):
                    name = inner[len("text:"):]
                    if not name:
                        return template
                    parts.append(("text", name))
                    continue
                if "|" in inner:
                    key, flt = inner.split("|", 1)
                    key = key.strip()
                    if flt not in ("capitalize", "lower", "upper"):
                        return template
                else:
                    key = inner.strip()
                    flt = None
                if not key or "}" in key or "{" in key:
                    return template
                parts.append(("val", key, flt))
            elif ch == "}":
                if i < len(template) and template[i] == "}":
                    i += 1
                literal.append("}")
            else:
                literal.append(ch)
        if literal:
            parts.append(("lit", "".join(literal)))
        out = []
        for part in parts:
            if part[0] == "lit":
                out.append(part[1])
            elif part[0] == "text":
                out.append(self.state["texts"].get(part[1], ""))
            else:
                _, key, flt = part
                value = self.lookup(key)
                if isinstance(value, str):
                    text = value
                elif is_number(value):
                    text = str(value)
                elif isinstance(value, bool):
                    text = "true" if value else "false"
                else:
                    text = ""
                if flt == "capitalize":
                    text = text[:1].upper() + text[1:]
                elif flt == "lower":
                    text = text.lower()
                elif flt == "upper":
                    text = text.upper()
                out.append(text)
        return "".join(out)


def operand_value(operand, ctx):
    if isinstance(operand, dict) and "value" in operand:
        return ctx.lookup(operand["value"])
    return operand


def value_equals(left, right):
    if left is None and right is None:
        return True
    if left is None or right is None:
        other = right if left is None else left
        return isinstance(other, str) and other == ""
    if isinstance(left, bool) or isinstance(right, bool):
        return isinstance(left, bool) and isinstance(right, bool) and left == right
    if is_number(left) and is_number(right):
        return left == right
    if isinstance(left, str) and isinstance(right, str):
        return left == right
    if is_number(left) and isinstance(right, str):
        try:
            return int(right.strip()) == left
        except ValueError:
            return False
    if isinstance(left, str) and is_number(right):
        try:
            return int(left.strip()) == right
        except ValueError:
            return False
    return False


def operand_number(operand, ctx):
    value = operand_value(operand, ctx)
    if is_number(value):
        return value
    if isinstance(value, str):
        try:
            return int(value.strip())
        except ValueError:
            return None
    if isinstance(value, bool):
        return 1 if value else 0
    return None


def condition_holds(test, ctx):
    if "all" in test:
        return all(condition_holds(item, ctx) for item in test["all"])
    if "any" in test:
        return any(condition_holds(item, ctx) for item in test["any"])
    subject_bool = None
    if "hovered" in test and test["hovered"] is not None:
        subject_bool = ctx.is_hovered(test["hovered"])
    elif "pressed" in test and test["pressed"] is not None:
        subject_bool = ctx.state.get("pressed") == test["pressed"]
    elif "focused" in test and test["focused"] is not None:
        subject_bool = ctx.state.get("focused") == test["focused"]
    if subject_bool is not None:
        for name, truth in (("is", True), ("not", False)):
            if name in test and test[name] is not None and isinstance(test[name], bool):
                return subject_bool == test[name]
        if "is" in test or "not" in test:
            return False
        return subject_bool
    key = test.get("value")
    if key is None:
        return False
    left = ctx.lookup(key)
    if "is" in test:
        return value_equals(left, operand_value(test["is"], ctx))
    if "not" in test:
        return not value_equals(left, operand_value(test["not"], ctx))
    if "more_than" in test:
        if not is_number(left) and not isinstance(left, str):
            return False
        l = left if is_number(left) else _parse_int(left)
        r = operand_number(test["more_than"], ctx)
        return l is not None and r is not None and l > r
    if "less_than" in test:
        if not is_number(left) and not isinstance(left, str):
            return False
        l = left if is_number(left) else _parse_int(left)
        r = operand_number(test["less_than"], ctx)
        return l is not None and r is not None and l < r
    if "empty" in test:
        if left is None:
            is_empty = True
        elif isinstance(left, str):
            is_empty = left == ""
        elif isinstance(left, (list, dict)):
            is_empty = len(left) == 0
        else:
            is_empty = False
        return is_empty == bool(test["empty"])
    return False


def _parse_int(text):
    if not isinstance(text, str):
        return None
    try:
        return int(text.strip())
    except ValueError:
        return None


def conditions_hold(tests, ctx):
    return all(condition_holds(test, ctx) for test in (tests or []))


def number_ref(ref, ctx):
    if ref is None:
        return None
    if is_number(ref):
        return ref
    if isinstance(ref, dict) and "value" in ref:
        return ctx.lookup_number(ref["value"])
    return None


def resolve_element(element, ctx):
    if not conditions_hold(element.get("when"), ctx):
        return None
    resolved = copy.deepcopy(element)
    for case in element.get("cases") or []:
        if conditions_hold(case.get("when"), ctx):
            for key, value in (case.get("fields") or {}).items():
                resolved[key] = copy.deepcopy(value)
            break
    if resolved.get("hidden"):
        return None
    for key in ("sprite", "color", "style"):
        value = resolved.get(key)
        if isinstance(value, dict) and "value" in value:
            text = ctx.lookup_text(value["value"])
            resolved[key] = text if text else None
    alpha = resolved.get("alpha")
    if isinstance(alpha, dict) and "value" in alpha:
        number = ctx.lookup_number(alpha["value"])
        if number is not None:
            resolved["alpha"] = max(0, min(255, number))
    if resolved.get("width") is not None:
        value = number_ref(resolved["width"], ctx)
        if value is not None:
            resolved["rect"][2] = value
    if resolved.get("height") is not None:
        value = number_ref(resolved["height"], ctx)
        if value is not None:
            resolved["rect"][3] = value
    return resolved


def shift_offset(element, ctx):
    x = 0
    y = 0
    for rule in element.get("shift") or []:
        value = ctx.lookup_number(rule["value"])
        if value is None:
            value = rule["from"]
        x += (value - rule["from"]) * rule["x"]
        y += (value - rule["from"]) * rule["y"]
    return x, y


def first_value_position(ctx, keys):
    for pair in keys or []:
        x = ctx.lookup_number(pair[0])
        y = ctx.lookup_number(pair[1])
        if x is not None and y is not None:
            return x, y
    return None


def follow_position(follow, width, height, ctx, origins):
    what = follow.get("what")
    keys = follow.get("keys") or []
    if what == "pointer":
        base = ctx.state.get("pointer") or first_value_position(ctx, keys)
    elif what == "tile":
        base = ctx.state.get("tile") or first_value_position(ctx, keys)
    elif what in ("part", "entry"):
        found = None
        hovers = []
        if isinstance(ctx.state.get("hovered"), str):
            hovers.append(ctx.state["hovered"])
        hovers.extend(ctx.state.get("hovers") or [])
        if isinstance(ctx.state.get("hovered"), str):
            hovers.append(ctx.state["hovered"])
        for key in hovers:
            if key in origins:
                found = origins[key]
                break
            if isinstance(key, str) and "#" in key:
                head = key.split("#", 1)[0]
                if head in origins:
                    found = origins[head]
                    break
        base = found or first_value_position(ctx, keys)
    else:
        base = first_value_position(ctx, keys)
    if base is None:
        return None
    offset = follow.get("offset")
    if not isinstance(offset, list):
        offset = [0, 0]
    x = base[0] + offset[0]
    y = base[1] + offset[1]
    flip = follow.get("flip")
    if isinstance(flip, list):
        if x + width > flip[0]:
            x = flip[0] - width
        if y + height > flip[1]:
            y = flip[1] - height
    inside = follow.get("inside")
    if isinstance(inside, list):
        max_x = inside[0] + inside[2] - width
        max_y = inside[1] + inside[3] - height
        x = min(max(x, inside[0]), max(max_x, inside[0]))
        y = min(max(y, inside[1]), max(max_y, inside[1]))
    return x, y


def choose_sprite(shared, sprite_key, state_name):
    sprite = shared["sprites"].get(sprite_key)
    if sprite is None:
        return None
    states = sprite.get("states") or {}
    rect = states.get(state_name, sprite["rect"]) if state_name is not None else sprite["rect"]
    return sprite, rect


def state_name_of(resolved, ctx):
    state = resolved.get("state")
    if isinstance(state, str):
        return state
    if isinstance(state, dict) and "value" in state:
        return ctx.lookup_text(state["value"])
    return None


def push_sprite_piece(output, px, py, src, width, height):
    if width <= 0 or height <= 0 or src[2] <= 0 or src[3] <= 0:
        return
    output.append([px, py, width, height])


def draw_text_lines(resolved, ctx, output, x, y):
    template = resolved.get("text") or ""
    text = ctx.render(template)
    if ctx.item is not None and ctx.item.get("item.link") is True and text.startswith("*"):
        text = text[1:]
    if text == "":
        return
    line_height = resolved.get("line_height")
    if line_height is None:
        line_height = 16
    max_lines = resolved.get("max_lines")
    if max_lines is None:
        max_lines = 2**31 - 1
    max_lines = max(max_lines, 0)
    lines = text.split("\n")[:max_lines]
    wrap = resolved.get("wrap")
    for index, line in enumerate(lines):
        if line == "" and wrap is None and index > 0:
            continue
        output.append([
            x,
            y + index * line_height,
            resolved["rect"][2],
            resolved["rect"][3],
        ])


def password_strength(text):
    length = len(text)
    strength = length - 6 if length > 6 else 0
    kinds = 0
    has_upper = any("A" <= ch <= "Z" for ch in text)
    if has_upper:
        strength += 1
    has_lower = any(ch >= "a" for ch in text)
    if has_lower:
        strength += 1
    digits = sum(1 for ch in text if "0" <= ch <= "9")
    if digits >= 1:
        strength += 1
        kinds += 1
    if has_upper:
        kinds += 1
    if has_lower:
        kinds += 1
    symbols = sum(1 for ch in text if ch in "!_-+*^@&")
    if symbols >= 1:
        strength += 1
        kinds += 1
    if kinds <= 1 and strength > 5:
        strength = 5
    if kinds <= 2:
        cap = 7 if length >= 16 else 6
        if cap < strength:
            strength = cap
    if kinds >= 4:
        strength += 1
    return min(strength, 10)


ROUND_INSETS = [
    [0, -1, 0, 0, 0, 0, 0, 0, 0],
    [0, -1, 0, 0, 0, 0, 0, 0, 0],
    [1, 0, -1, 0, 0, 0, 0, 0, 0],
    [1, 0, -1, 0, 0, 0, 0, 0, 0],
    [1, 0, -1, 0, 0, 0, 0, 0, 0],
    [2, 1, 0, -1, 0, 0, 0, 0, 0],
    [2, 1, 0, -1, 0, 0, 0, 0, 0],
    [3, 1, 1, 0, -1, 0, 0, 0, 0],
    [3, 1, 1, 0, -1, 0, 0, 0, 0],
    [4, 2, 1, 1, 0, -1, 0, 0, 0],
    [4, 2, 1, 1, 0, -1, 0, 0, 0],
    [5, 2, 1, 1, 1, 0, -1, 0, 0],
    [4, 3, 2, 1, 1, 0, -1, 0, 0],
    [4, 3, 2, 1, 0, -1, 0, 0, 0],
    [5, 3, 2, 1, 1, 0, -1, 0, 0],
    [5, 4, 2, 2, 1, 0, -1, 0, 0],
    [6, 4, 3, 2, 1, 1, 0, -1, 0],
    [6, 4, 3, 2, 1, 1, 0, -1, 0],
    [7, 5, 3, 2, 2, 1, 1, 0, -1],
    [7, 5, 4, 3, 2, 1, 1, 0, -1],
    [8, 5, 4, 3, 2, 1, 1, 1, 0],
    [8, 6, 4, 3, 2, 2, 1, 1, 0],
]


def round_rect_inset(row, corner_width, corner_height):
    if corner_width == corner_height and 0 <= corner_width < 22:
        insets = ROUND_INSETS[corner_width]
        if row < 0 or row >= 9 or insets[row] < 0:
            return 0
        return insets[row]
    radius_x = corner_width / 2.0
    radius_y = corner_height / 2.0
    near_edge = row + 0.5
    if near_edge >= radius_y or radius_y <= 0.0:
        return 0
    t = (radius_y - near_edge) / radius_y
    return int(radius_x * (1.0 - math.sqrt(max(0.0, 1.0 - t * t))) + 0.5)


def draw_rounded_frame(output, x, y, width, height, rounded):
    if width <= 0 or height <= 0:
        return
    radius = rounded["radius"]

    def inset(row):
        return round_rect_inset(row, radius[0], radius[1])

    def push_fill(rect):
        if rect[2] > 0 and rect[3] > 0:
            output.append(rect)

    for row in range(height):
        current = inset(min(row, height - 1 - row))
        row_width = width - 2 * current
        if row_width <= 0:
            continue
        push_fill([x + current, y + row, row_width, 1])
        if row == 0 or row == height - 1:
            push_fill([x + current, y + row, row_width, 1])
            continue
        nearer = inset(row - 1 if row < height - 1 - row else row + 1)
        pen_width = max(nearer - 1 - current, 0) + 1
        push_fill([x + current, y + row, pen_width, 1])
        push_fill([x + width - current - pen_width, y + row, pen_width, 1])
    if rounded.get("inner_line") is not None:
        push_fill([x + 1, y + 1, width - 2, 1])
        push_fill([x + 1, y + 1, 1, height])


def draw_edit_strength(shared, resolved, ctx, output, x, y, width, height, strength):
    sprites = shared["sprites"]
    for key, px, py in (
        (strength["sprite"], x + width + strength["place"][0], y + strength["place"][1]),
        (
            strength["back"],
            x + width + strength["back_place"][0],
            y + height + strength["back_place"][1],
        ),
    ):
        sprite = sprites.get(key)
        if sprite is not None:
            output.append([px, py, sprite["rect"][2], sprite["rect"][3]])
    value = resolved.get("value")
    text_value = ctx.lookup_text(value) if value is not None else ""
    level = password_strength(text_value)
    sprite = sprites.get(strength["fill"])
    if sprite is not None:
        fill_width = strength["fill_step"] * level
        output.append([
            x + width + strength["fill_place"][0],
            y + height + strength["fill_place"][1],
            fill_width,
            1,
        ])


def draw_edit(shared, resolved, ctx, output, x, y):
    width = resolved["rect"][2]
    height = resolved["rect"][3]
    look_name = resolved.get("look") or "standard"
    looks = shared["theme"]["edit_look"]
    look = looks.get(look_name) or looks.get("standard")
    text_offset = look.get("text_offset") if look is not None else None
    if text_offset is None:
        text_offset = [5, 3]
    if look is not None:
        rounded = look.get("rounded")
        if rounded is not None:
            draw_rounded_frame(output, x, y, width, height, rounded)
        else:
            sprites = shared["sprites"]
            body = look.get("body")
            if body is not None and body in sprites:
                sprite = sprites[body]
                box_width = min(width, sprite["rect"][2] + 3) - 3
                if box_width > 0:
                    output.append([x, y, box_width, sprite["rect"][3]])
            end = look.get("end")
            if end is not None and end in sprites:
                sprite = sprites[end]
                output.append([x + width - 3, y, sprite["rect"][2], sprite["rect"][3]])
    value = resolved.get("value")
    text_value = ctx.lookup_text(value) if value is not None else ""
    masked = ("*" * len(text_value)) if resolved.get("password") else text_value
    strength = look.get("strength") if look is not None else None
    if resolved.get("strength") and strength is not None:
        draw_edit_strength(shared, resolved, ctx, output, x, y, width, height, strength)
    output.append([
        x + text_offset[0],
        y + text_offset[1],
        width - 8,
        height,
    ])
    if resolved.get("strength") and strength is not None:
        level = password_strength(text_value)
        words = strength.get("words") or []
        if level <= 4:
            index = 0
        elif level <= 6:
            index = 1
        elif level <= 9:
            index = 2
        else:
            index = 3
        index = min(index, max(len(words) - 1, 0))
        place = strength["words_place"]
        output.append([
            x + width + place[0],
            y + place[1],
            0,
            0,
        ])


def draw_normal_element(shared, resolved, ctx, output, x, y):
    kind = resolved.get("kind")
    rect = resolved["rect"]
    if kind == "fill":
        output.append([x, y, rect[2], rect[3]])
        return
    if kind in ("image", "button", "toggle"):
        sprite_key = resolved.get("sprite") or ""
        state_name = state_name_of(resolved, ctx)
        if kind == "toggle":
            key = resolved.get("value")
            value = ctx.lookup(key) if key is not None else None
            if isinstance(value, bool):
                on = value
            elif isinstance(value, str):
                on = value in ("on", "true")
            elif is_number(value):
                on = value != 0
            else:
                on = False
            state_name = "on" if on else "off"
        if state_name is None:
            sprite = shared["sprites"].get(sprite_key)
            states = (sprite.get("states") or {}) if sprite is not None else {}
            if ctx.is_hovered_exact(resolved["id"]):
                if "hover" in states:
                    state_name = "hover"
            elif ctx.state.get("pressed") == resolved["id"]:
                if "pressed" in states:
                    state_name = "pressed"
        chosen = choose_sprite(shared, sprite_key, state_name)
        if chosen is not None:
            sprite, source = chosen
            src = list(source)
            drawable = True
            frames = sprite.get("frames")
            if frames is not None and resolved.get("frame") is not None:
                requested = number_ref(resolved["frame"], ctx)
                if requested is None:
                    requested = 0
                count = max(frames.get("count", 0), 1)
                if requested < 0 or requested >= count:
                    drawable = False
                else:
                    src[0] += requested * frames["step"][0]
                    src[1] += requested * frames["step"][1]
            if drawable:
                nine_part = sprite.get("slices") is not None
                dst_w = (
                    rect[2]
                    if resolved.get("width") is not None or nine_part
                    else source[2]
                )
                dst_h = (
                    rect[3]
                    if resolved.get("height") is not None or resolved.get("grow") or nine_part
                    else source[3]
                )
                if not nine_part:
                    if resolved.get("width") is not None:
                        src[2] = min(src[2], rect[2])
                    if resolved.get("height") is not None:
                        src[3] = min(src[3], rect[3])
                push_sprite_piece(output, x, y, src, dst_w, dst_h)
        return
    if kind == "label":
        draw_text_lines(resolved, ctx, output, x, y)
        return
    if kind == "edit":
        draw_edit(shared, resolved, ctx, output, x, y)
        return
    if kind == "picture":
        key = resolved.get("value") or ""
        value = ctx.lookup(key)
        if value is None:
            value = key if key in shared["sprites"] else ""
        align = resolved.get("align") or "top-left"
        state_name = state_name_of(resolved, ctx)
        drawn = False
        if isinstance(value, str):
            sprite_key = value
            if sprite_key == "":
                drawn = True
            else:
                chosen = choose_sprite(shared, sprite_key, state_name)
                if chosen is not None:
                    sprite, source = chosen
                    drawable = True
                    frames = sprite.get("frames")
                    if frames is not None and resolved.get("frame") is not None:
                        requested = number_ref(resolved["frame"], ctx)
                        if requested is None:
                            requested = 0
                        count = max(frames.get("count", 0), 1)
                        if requested < 0 or requested >= count:
                            drawable = False
                    if drawable:
                        if align == "center":
                            px = x + trunc_div(rect[2], 2) - trunc_div(source[2], 2)
                            py = y + trunc_div(rect[3], 2) - trunc_div(source[3], 2)
                        else:
                            px, py = x, y
                        output.append([px, py, source[2], source[3]])
                    drawn = True
        if not drawn:
            kind_name = resolved.get("picture_kind") or "item-icon"
            rule = shared["theme"]["picture_kind"].get(kind_name) or {}
            frame = 0
            if resolved.get("frame") is not None:
                value_number = number_ref(resolved["frame"], ctx)
                frame = value_number if value_number is not None else 0
            frames = rule.get("frames", 1)
            if frames > 0 and 0 <= frame < frames:
                output.append([x, y, rect[2], rect[3]])
        return
    if kind == "bar":
        key = resolved.get("value")
        value = ctx.lookup_number(key) if key is not None else None
        if value is None:
            value = 0
        max_ref = resolved.get("max")
        if max_ref is not None:
            max_value = number_ref(max_ref, ctx)
            if max_value is None:
                max_value = 0
        else:
            max_value = 100
        length = resolved.get("length")
        if length is None:
            length = rect[2]
        if max_value > 0:
            drawn = max(0, min(trunc_div(length * value, max_value), length))
        else:
            drawn = 0
        segments = resolved.get("segments")
        if segments is not None and segments > 0:
            step = max(length / segments, 1.0)
            drawn = int(math.floor(drawn / step) * step)
        background = resolved.get("bar_background")
        if background is not None:
            chosen = choose_sprite(shared, background, None)
            if chosen is not None:
                _, source = chosen
                output.append([x, y, source[2], source[3]])
        direction_value = resolved.get("direction")
        if isinstance(direction_value, str):
            direction = direction_value
        elif isinstance(direction_value, dict) and "value" in direction_value:
            key = direction_value["value"]
            if key in ("left", "right", "up", "down"):
                direction = key
            else:
                direction = ctx.lookup_text(key)
        else:
            direction = "right"
        sprite_key = resolved.get("sprite")
        chosen = choose_sprite(shared, sprite_key, None) if sprite_key else None
        if chosen is not None:
            if drawn > 0:
                _, source = chosen
                width = min(drawn, source[2])
                height = min(drawn, source[3])
                if direction == "left":
                    output.append([x + length - width, y, width, source[3]])
                elif direction == "up":
                    output.append([x, y + length - height, source[2], height])
                elif direction == "down":
                    output.append([x, y, source[2], height])
                else:
                    output.append([x, y, width, source[3]])
        elif drawn > 0:
            if direction == "left":
                output.append([x + length - drawn, y, drawn, rect[3]])
            elif direction == "up":
                output.append([x, y + length - drawn, rect[2], drawn])
            elif direction == "down":
                output.append([x, y, rect[2], drawn])
            else:
                output.append([x, y, drawn, rect[3]])
        return
    if kind == "figure":
        output.append([x, y, rect[2], rect[3]])
        return
    if kind == "special":
        draw_special(shared, resolved, ctx, output, x, y)


def draw_special(shared, resolved, ctx, output, x, y):
    name = resolved.get("special") or ""
    if name == "credits-scroll":
        settings = resolved.get("settings") or {}
        source = settings.get("source")
        if not isinstance(source, str):
            return
        rows = ctx.lookup(source)
        if not isinstance(rows, list):
            return
        styles = settings.get("styles")
        if not isinstance(styles, dict):
            styles = {}
        name_indent = settings.get("name_indent")
        if not is_number(name_indent):
            name_indent = 0
        for row in rows:
            if not isinstance(row, dict):
                continue
            text = as_text(row.get("item.text"))
            if text is None:
                text = as_text(row.get("text")) if "text" in row else None
            if text is None:
                text = ""
            style_key = as_text(row.get("item.style"))
            if style_key is None:
                style_key = as_text(row.get("style")) if "style" in row else None
            if style_key is None:
                style_key = "n"
            row_y = row.get("item.y") if "item.y" in row else row.get("y")
            row_y = as_number(row_y)
            if row_y is None:
                row_y = 0
            style_name = styles.get(style_key)
            if not isinstance(style_name, str):
                style_name = "dialog"
            if style_name not in shared["theme"]["styles"]:
                continue
            indent = name_indent if style_key in ("n", "s") else 0
            output.append([x + indent, row_y, 0, 0])
            if style_key == "t" and isinstance(settings.get("title_underline"), dict):
                underline = settings["title_underline"]

                def number(name):
                    value = underline.get(name)
                    if is_number(value):
                        return value
                    if isinstance(value, str):
                        try:
                            return int(value.strip())
                        except ValueError:
                            return 0
                    return 0

                output.append([
                    number("x"),
                    row_y + number("dy"),
                    number("width"),
                    number("height"),
                ])
        return
    output.append([x, y, resolved["rect"][2], resolved["rect"][3]])


def scrollbar_thumb_offset(travel, count, visible, top_row):
    if count <= visible or visible == 0 or travel <= 0:
        return 0
    max_top = count - visible
    top = max(0, min(top_row, max_top))
    ratio = top / max_top
    return int(travel * ratio)


def draw_scrollbar(shared, resolved, ctx, output, parent_origin):
    target = resolved.get("target") or ""
    list_element = next(
        (element for element in ctx.screen.get("elements", []) if element["id"] == target),
        None,
    )
    if list_element is None:
        rows = 0
        visible = 0
    else:
        source = list_element.get("source")
        value = ctx.lookup(source) if source is not None else None
        rows = len(value) if isinstance(value, list) else 0
        rows_value = list_element.get("rows")
        visible = max(rows_value if rows_value is not None else rows, 0)
    top_row = int(ctx.lookup_number(ctx.screen["key"] + ".scroll") or 0)
    travel = resolved.get("travel") or 0
    position = resolved.get("position")
    if position is not None:
        offset = number_ref(position, ctx)
        thumb_offset = int(offset) if offset is not None else scrollbar_thumb_offset(
            travel, rows, visible, top_row
        )
    else:
        thumb_offset = scrollbar_thumb_offset(travel, rows, visible, top_row)

    def draw_part(part_name, part, offset_y):
        if not isinstance(part, dict):
            return
        sprite_key = part.get("sprite")
        part_hovered = ctx.is_hovered_exact(
            f"{resolved['id']}#{part_name}"
        ) or ctx.is_hovered_exact(f"{resolved['id']}:{part_name}")
        state_name = None
        if part_hovered:
            sprite = shared["sprites"].get(sprite_key)
            if sprite is not None and "hover" in (sprite.get("states") or {}):
                state_name = "hover"
        chosen = choose_sprite(shared, sprite_key, state_name)
        if chosen is not None:
            _, source = chosen
            output.append([
                parent_origin[0] + part["rect"][0],
                parent_origin[1] + part["rect"][1] + offset_y,
                source[2],
                source[3],
            ])

    draw_part("up", resolved.get("up"), 0)
    draw_part("down", resolved.get("down"), 0)
    draw_part("thumb", resolved.get("thumb"), thumb_offset)


def draw_slider(shared, resolved, ctx, output, parent_origin):
    min_ref = resolved.get("min")
    if min_ref is not None:
        minimum = number_ref(min_ref, ctx)
        if minimum is None:
            minimum = 0
    else:
        minimum = 0
    max_ref = resolved.get("max")
    if max_ref is not None:
        maximum = number_ref(max_ref, ctx)
        if maximum is None:
            maximum = 0
    else:
        maximum = 100
    value_key = resolved.get("value")
    value = ctx.lookup_number(value_key) if value_key is not None else None
    if value is None:
        value = minimum
    travel = resolved.get("travel") or 0
    if maximum > minimum:
        offset = int((value - minimum) / (maximum - minimum) * travel)
    else:
        offset = 0
    knob = resolved.get("knob")
    if isinstance(knob, dict):
        state_name = None
        if ctx.is_hovered_exact(resolved["id"]) or ctx.state.get("pressed") == resolved["id"]:
            sprite = shared["sprites"].get(knob["sprite"])
            if sprite is not None:
                states = sprite.get("states") or {}
                if "hover" in states or "grabbed" in states:
                    if "grabbed" in states and ctx.state.get("pressed") == resolved["id"]:
                        state_name = "grabbed"
                    else:
                        state_name = "hover"
        chosen = choose_sprite(shared, knob["sprite"], state_name)
        if chosen is not None:
            _, source = chosen
            output.append([
                parent_origin[0] + knob["rect"][0] + offset,
                parent_origin[1] + knob["rect"][1],
                source[2],
                source[3],
            ])


def row_field_number(row, key):
    if not isinstance(row, dict):
        return None
    if key in row:
        value = row[key]
    else:
        short = key[len("item."):] if key.startswith("item.") else key
        value = row.get(short)
    return as_number(value)


def list_cell_height(list_element, row, ctx, default):
    cell_height = list_element.get("cell_height")
    if cell_height is None:
        return default
    if is_number(cell_height):
        return cell_height
    if isinstance(cell_height, dict) and "value" in cell_height:
        key = cell_height["value"]
        value = row_field_number(row, key)
        if value is None:
            value = ctx.lookup_number(key)
        return value if value is not None else default
    return default


def visible_entries(list_element, ctx):
    source = list_element.get("source")
    value = ctx.lookup(source) if source is not None else None
    rows = value if isinstance(value, list) else []
    count = len(rows)
    rows_option = list_element.get("rows")
    visible_rows = max(rows_option if rows_option is not None else count, 0)
    columns_option = list_element.get("columns")
    columns = max(columns_option if columns_option is not None else 1, 0)
    cell = list_element.get("cell")
    if cell is None:
        cell = [0, 0]
    flow = list_element.get("flow") or "down"
    places = list_element.get("places")
    if isinstance(places, dict) and str(count) in places:
        positions = places[str(count)]
        limit = max(len(positions), visible_rows * columns)
        entries = []
        for index in list(range(count))[:limit]:
            part = positions[index] if index < len(positions) else [0, 0]
            entries.append((index, (part[0], part[1])))
        return [], entries, count
    top_row = max(ctx.lookup_number(ctx.screen["key"] + ".scroll") or 0, 0)
    visible_count = visible_rows * max(columns, 1)
    start = top_row * max(columns, 1)
    entries = []
    if flow == "inventory":
        for index, row in enumerate(rows):
            col_coord = row_field_number(row, "item.column")
            row_coord = row_field_number(row, "item.row")
            if col_coord is not None and row_coord is not None:
                col = max(col_coord, 0)
                absolute_row = max(row_coord, 0)
            else:
                if index < start:
                    continue
                slot = index - start
                if slot >= visible_count:
                    break
                cols = max(columns, 1)
                col = slot % cols
                absolute_row = slot // cols + top_row
            if absolute_row < top_row or absolute_row >= top_row + visible_rows:
                continue
            row_in_view = absolute_row - top_row
            entries.append((index, (int(col) * cell[0], int(row_in_view) * cell[1])))
            if len(entries) >= visible_count:
                break
        return rows, entries, count
    if flow == "down" and list_element.get("cell_height") is not None:
        cols = max(columns, 1)
        column_y = [0] * max(cols, 1)
        for slot in range(visible_count):
            index = start + slot
            if index >= count:
                break
            col = slot // visible_rows if visible_rows != 0 else slot % cols
            if col >= len(column_y):
                column_y.extend([0] * (col + 1 - len(column_y)))
            height = list_cell_height(list_element, rows[index], ctx, cell[1])
            entries.append((index, (int(col) * cell[0], column_y[col])))
            column_y[col] += height
        return rows, entries, count
    for slot in range(visible_count):
        index = start + slot
        if index >= count:
            break
        if flow == "down" and visible_rows > 0:
            col = slot // visible_rows
            row = slot % visible_rows
        else:
            cols = max(columns, 1)
            col = slot % cols
            row = slot // cols
        entries.append((index, (col * cell[0], row * cell[1])))
    return rows, entries, count


def list_entries(resolved, ctx):
    all_rows, entries, _ = visible_entries(resolved, ctx)
    out = []
    source = resolved.get("source")
    source_rows = ctx.lookup(source) if source is not None else None
    for index, place in entries:
        if index < len(all_rows):
            row = all_rows[index]
        elif isinstance(source_rows, list) and index < len(source_rows):
            row = source_rows[index]
        else:
            row = {}
        out.append((index, place, row))
    return out


def row_map(row, index, hovered):
    mapping = copy.deepcopy(row) if isinstance(row, dict) else {}
    mapping["item.index"] = index
    mapping["item.hovered"] = hovered
    if "item.selected" not in mapping:
        mapping["item.selected"] = False
    return mapping


def evaluate_screen_inner(shared, state, screen_key, output, front_items):
    screen = shared["screens"].get(screen_key)
    if screen is None:
        return
    root_ctx = Context(shared, screen, state)
    if not conditions_hold(screen.get("when"), root_ctx):
        return
    layout_rect = screen["rect"]
    for layout in screen.get("layouts") or []:
        if conditions_hold(layout.get("when"), root_ctx):
            layout_rect = layout["rect"]
            break
    screen_origin = (layout_rect[0], layout_rect[1])
    origins = {}
    follow = screen.get("follow")
    if follow is not None:
        position = follow_position(
            follow, screen["rect"][2], screen["rect"][3], root_ctx, origins
        )
        if position is not None:
            screen_origin = position
    list_ids = {
        element["id"]
        for element in screen.get("elements", [])
        if element.get("kind") == "list"
    }
    visible = {}
    front_ids = set()
    for element in screen.get("elements", []):
        parent = element.get("parent")
        if parent is not None and parent in list_ids:
            continue
        if parent is not None and visible.get(parent) is False:
            visible[element["id"]] = False
            continue
        parent_origin = origins.get(parent, screen_origin)
        resolved = resolve_element(element, root_ctx)
        if resolved is None:
            visible[element["id"]] = False
            continue
        sx, sy = shift_offset(resolved, root_ctx)
        abs_x = parent_origin[0] + resolved["rect"][0] + sx
        abs_y = parent_origin[1] + resolved["rect"][1] + sy
        element_follow = resolved.get("follow")
        if element_follow is not None:
            position = follow_position(
                element_follow,
                resolved["rect"][2],
                resolved["rect"][3],
                root_ctx,
                origins,
            )
            if position is not None:
                abs_x = position[0] + sx
                abs_y = position[1] + sy
        in_front = bool(resolved.get("in_front")) or (
            parent is not None and parent in front_ids
        )
        if in_front:
            front_ids.add(element["id"])
        visible[element["id"]] = True
        origins[element["id"]] = (abs_x, abs_y)
        start = len(output)
        kind = resolved.get("kind")
        if kind == "list":
            cell = resolved.get("cell")
            if cell is None:
                cell = [resolved["rect"][2], resolved["rect"][3]]
            sprite_key = resolved.get("sprite")
            if isinstance(sprite_key, str) and sprite_key != "":
                sprite = shared["sprites"].get(sprite_key)
                if sprite is not None:
                    cell_w = sprite["rect"][2]
                    cell_h = sprite["rect"][3]
                    if resolved.get("tile"):
                        columns = max(
                            0, resolved["columns"] if resolved.get("columns") is not None else 1
                        )
                        rows = max(
                            0, resolved["rows"] if resolved.get("rows") is not None else 0
                        )
                        for row in range(rows):
                            for column in range(columns):
                                push_sprite_piece(
                                    output,
                                    abs_x + column * cell[0] + ((cell[0] - cell_w) // 2),
                                    abs_y + row * cell[1] + ((cell[1] - cell_h) // 2),
                                    sprite["rect"],
                                    cell_w,
                                    cell_h,
                                )
                    else:
                        push_sprite_piece(output, abs_x, abs_y, sprite["rect"], cell_w, cell_h)
            children = [
                child
                for child in screen.get("elements", [])
                if child.get("parent") == element["id"]
            ]
            for index, place, row in list_entries(resolved, root_ctx):
                entry_x = parent_origin[0] + resolved["rect"][0] + place[0] + sx
                entry_y = parent_origin[1] + resolved["rect"][1] + place[1] + sy
                entry_hover = f"{element['id']}#{index}"
                origins[entry_hover] = (entry_x, entry_y)
                hovered = root_ctx.is_hovered_exact(entry_hover)
                mapping = row_map(row, index, hovered)
                column = trunc_div(place[0], cell[0]) if cell[0] != 0 else 0
                row_index = trunc_div(place[1], cell[1]) if cell[1] != 0 else 0
                if "item.row" not in mapping:
                    mapping["item.row"] = row_index
                if "item.column" not in mapping:
                    mapping["item.column"] = column
                item_ctx = root_ctx.with_item(mapping)
                for child in children:
                    child_resolved = resolve_element(child, item_ctx)
                    if child_resolved is None:
                        continue
                    csx, csy = shift_offset(child_resolved, item_ctx)
                    child_x = entry_x + child_resolved["rect"][0] + csx
                    child_y = entry_y + child_resolved["rect"][1] + csy
                    draw_normal_element(
                        shared, child_resolved, item_ctx, output, child_x, child_y
                    )
        elif kind == "scrollbar":
            draw_scrollbar(shared, resolved, root_ctx, output, parent_origin)
        elif kind == "slider":
            draw_slider(shared, resolved, root_ctx, output, parent_origin)
        else:
            draw_normal_element(shared, resolved, root_ctx, output, abs_x, abs_y)
        if in_front:
            front_items.extend(output[start:])
            del output[start:]
    _ = visible


def evaluate_all(shared, state):
    screens = list(state["open"])
    screens.sort(
        key=lambda key: shared["screens"].get(key, {}).get("layer", 2**31 - 1)
    )
    output = []
    front = []
    for key in screens:
        evaluate_screen_inner(shared, state, key, output, front)
    output.extend(front)
    return output


def main_draw(shared, key):
    screen = shared["screens"][key]
    previews = screen.get("previews") or []
    preview = next((item for item in previews if item.get("main")), None)
    if preview is None and previews:
        preview = previews[0]
    values = {
        name: initial_value(defn)
        for name, defn in shared["values"].items()
    }
    if preview is not None:
        for name, value in (preview.get("values") or {}).items():
            values[name] = copy.deepcopy(value)
    hovered = None
    hovers = []
    pressed = None
    focused = None
    if preview is not None:
        hover = preview.get("hover")
        if hover is not None:
            hovered = hover
        elif preview.get("hovers"):
            hovered = preview["hovers"][0]
        if preview.get("hovers"):
            hovers = list(preview["hovers"])
        elif hover is not None:
            hovers = [hover]
        pressed = preview.get("pressed")
        focused = preview.get("focused")
    open_screens = []
    if preview is not None:
        if preview.get("open"):
            open_screens = list(preview["open"])
            if key not in open_screens:
                open_screens.append(key)
        else:
            for behind in screen.get("behind") or []:
                if (
                    behind != key
                    and behind in shared["screens"]
                    and behind not in open_screens
                ):
                    open_screens.append(behind)
            if key in shared["screens"]:
                open_screens.append(key)
    else:
        open_screens = [key]
    texts = {
        name: defn["text"]
        for name, defn in shared["texts"].items()
        if defn.get("text") is not None
    }
    state = {
        "values": values,
        "hovered": hovered,
        "hovers": hovers,
        "pressed": pressed,
        "focused": focused,
        "open": open_screens,
        "texts": texts,
        "pointer": None,
        "tile": None,
    }
    items = evaluate_all(shared, state)
    return {
        "screen": key,
        "preview": preview.get("name") if preview is not None else None,
        "open": open_screens,
        "rects": items,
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
        json.dump(main_draw(data, sys.argv[3]), sys.stdout)
        return 0
    return 1


if __name__ == "__main__":
    raise SystemExit(main())

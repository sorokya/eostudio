/* EO Studio GUI export example viewer.
 * Written against GUIDE.md: it reads only the exported model (gui.js) and
 * draws every screen, preview, hover, page, scroll position and status message.
 * No outside resources are used. Node can require this file for the draw list.
 */
"use strict";

(function (root) {
  const hasOwn = (object, key) => Object.prototype.hasOwnProperty.call(object, key);
  const DEFAULT_BAR_MAX = 10 * 10;

  function screenWithBehind(data, screenKey) {
    const open = [];
    const screen = data.screens[screenKey];
    if (!screen) return open;
    for (const key of screen.behind || []) {
      if (key !== screenKey && data.screens[key] && !open.includes(key)) open.push(key);
    }
    open.push(screenKey);
    return open;
  }

  function initialScreen(data) {
    const keys = Object.keys(data.screens || {}).sort();
    let best = "";
    let bestLayer = Number.MAX_SAFE_INTEGER;
    for (const key of keys) {
      const screen = data.screens[key];
      if (!screen || screen.kind !== "screen") continue;
      const layer = typeof screen.layer === "number" ? screen.layer : Number.MAX_SAFE_INTEGER;
      if (!best || layer < bestLayer) {
        best = key;
        bestLayer = layer;
      }
    }
    return best || keys[0] || "";
  }

  function copy(value) {
    if (Array.isArray(value)) return value.map(copy);
    if (value && typeof value === "object") {
      const out = {};
      for (const key of Object.keys(value)) out[key] = copy(value[key]);
      return out;
    }
    return value;
  }

  function fitZoom(availWidth, availHeight) {
    return availWidth >= 1280 && availHeight >= 960 ? 2 : 1;
  }

  function parseInteger(text) {
    if (typeof text !== "string") return null;
    const trimmed = text.trim();
    if (!/^[+-]?[0-9]+$/.test(trimmed)) return null;
    const value = Number(trimmed);
    return Number.isSafeInteger(value) ? value : null;
  }

  function defaultForValue(def) {
    switch (def.type) {
      case "number":
        return 0;
      case "flag":
        return false;
      case "graphic":
        return def.choices && def.choices.length ? def.choices[0] : 0;
      case "figure":
        return {};
      case "list":
        return [];
      default:
        return "";
    }
  }

  function createState(data) {
    const state = {
      values: {},
      hovered: null,
      hovers: [],
      pressed: null,
      focused: null,
      open: [],
      texts: {},
      pointer: null,
      tile: null,
    };
    for (const def of Object.values(data.values)) {
      state.values[def.key] = hasOwn(def, "sample") && def.sample !== null
        ? copy(def.sample)
        : defaultForValue(def);
    }
    for (const [key, text] of Object.entries(data.texts)) {
      state.texts[key] = text.text === null || text.text === undefined ? "" : text.text;
    }
    return state;
  }

  function forPreview(data, screenKey, preview) {
    const state = createState(data);
    if (preview && preview.values) {
      for (const [key, value] of Object.entries(preview.values)) {
        state.values[key] = copy(value);
      }
    }
    state.hovered = preview && preview.hover ? preview.hover : null;
    state.hovers = preview
      ? (preview.hovers && preview.hovers.length
        ? preview.hovers.slice()
        : (preview.hover ? [preview.hover] : []))
      : [];
    state.pressed = preview && preview.pressed ? preview.pressed : null;
    state.focused = preview && preview.focused ? preview.focused : null;
    if (!preview || !preview.open || preview.open.length === 0) {
      state.open = screenWithBehind(data, screenKey);
    } else {
      state.open = preview.open.slice();
      if (!state.open.includes(screenKey)) state.open.push(screenKey);
    }
    return state;
  }

  function parseTemplate(template) {
    const parts = [];
    let literal = "";
    const chars = Array.from(template || "");
    let index = 0;
    while (index < chars.length) {
      const ch = chars[index++];
      if (ch === "{") {
        if (chars[index] === "{") {
          index++;
          literal += "{";
          continue;
        }
        if (literal) {
          parts.push({ kind: "literal", text: literal });
          literal = "";
        }
        let inner = "";
        let closed = false;
        while (index < chars.length) {
          const next = chars[index++];
          if (next === "}") {
            closed = true;
            break;
          }
          inner += next;
        }
        if (!closed) return { error: "unclosed {" };
        if (!inner) return { error: "empty placeholder" };
        if (inner.startsWith("text:")) {
          parts.push({ kind: "text", name: inner.slice(5) });
          continue;
        }
        let key = inner;
        let filter = null;
        const bar = inner.indexOf("|");
        if (bar >= 0) {
          key = inner.slice(0, bar).trim();
          const name = inner.slice(bar + 1);
          if (name === "capitalize" || name === "lower" || name === "upper") filter = name;
          else return { error: "unknown filter " + name };
        }
        parts.push({ kind: "value", key, filter });
      } else if (ch === "}" && chars[index] === "}") {
        index++;
        literal += "}";
      } else {
        literal += ch;
      }
    }
    if (literal) parts.push({ kind: "literal", text: literal });
    return { parts };
  }

  function capitalize(text) {
    if (!text) return "";
    const first = Array.from(text)[0];
    return first.toUpperCase() + text.slice(first.length);
  }

  function renderTemplate(template, lookup, texts) {
    const parsed = parseTemplate(template);
    if (parsed.error) return template || "";
    let out = "";
    for (const part of parsed.parts) {
      if (part.kind === "literal") out += part.text;
      else if (part.kind === "text") {
        if (hasOwn(texts, part.name)) out += texts[part.name];
      } else {
        const value = lookup(part.key);
        let text = "";
        if (typeof value === "string") text = value;
        else if (typeof value === "number") text = String(value);
        else if (typeof value === "boolean") text = String(value);
        if (part.filter === "capitalize") text = capitalize(text);
        else if (part.filter === "lower") text = text.toLowerCase();
        else if (part.filter === "upper") text = text.toUpperCase();
        out += text;
      }
    }
    return out;
  }

  function resolveColor(data, color) {
    if (typeof color !== "string") return "#000000";
    let text = color;
    if (!text.startsWith("#")) {
      if (hasOwn(data.theme.colors, text)) text = data.theme.colors[text];
      else return "#000000";
    }
    if (!/^#[0-9a-fA-F]{6}$/.test(text)) return "#000000";
    return text.toLowerCase();
  }

  function rgbFromHex(hex) {
    return [
      parseInt(hex.slice(1, 3), 16),
      parseInt(hex.slice(3, 5), 16),
      parseInt(hex.slice(5, 7), 16),
    ];
  }

  function hexFromRgb(rgb) {
    return "#" + rgb.map((part) => part.toString(16).padStart(2, "0")).join("");
  }

  function isHoveredExact(state, id) {
    return state.hovered === id || (state.hovers && state.hovers.includes(id));
  }

  function isHovered(state, id) {
    if (isHoveredExact(state, id)) return true;
    const check = (hover) => {
      if (typeof hover !== "string" || !hover.startsWith(id)) return false;
      const rest = hover.slice(id.length);
      return rest.startsWith("#") || rest.startsWith(":");
    };
    return Boolean(state.hovered && check(state.hovered)) ||
      (state.hovers || []).some(check);
  }

  function makeContext(data, state, screen, item, metrics) {
    function lookup(key) {
      if (key.startsWith("item.") && item) {
        if (hasOwn(item, key)) return item[key];
        const short = key.slice(5);
        if (hasOwn(item, short)) return item[short];
        if (key === "item.hovered") return false;
        if (key === "item.selected") return false;
      }
      if (key === screen.key + ".page") {
        const current = state.values[key];
        if (typeof current === "string" && current !== "") return current;
        if (screen.pages && screen.pages.length) return screen.pages[0];
        return undefined;
      }
      if (key === screen.key + ".scroll") {
        return hasOwn(state.values, key) ? state.values[key] : 0;
      }
      if (hasOwn(state.values, key)) return state.values[key];
      let searchEnd = key.length;
      while (true) {
        const dot = key.lastIndexOf(".", searchEnd - 1);
        if (dot < 0) break;
        const prefix = key.slice(0, dot);
        const field = key.slice(dot + 1);
        const map = state.values[prefix];
        if (map && typeof map === "object" && !Array.isArray(map)) {
          if (hasOwn(map, key)) return map[key];
          if (hasOwn(map, field)) return map[field];
          if (hasOwn(map, "item." + field)) return map["item." + field];
        }
        searchEnd = dot;
      }
      const def = data.values[key];
      if (def) {
        return hasOwn(def, "sample") && def.sample !== null
          ? def.sample
          : defaultForValue(def);
      }
      return undefined;
    }

    function lookupText(key) {
      const value = lookup(key);
      if (typeof value === "string") return value;
      if (typeof value === "number") return String(value);
      if (typeof value === "boolean") return String(value);
      return "";
    }

    function lookupNumber(key) {
      const value = lookup(key);
      if (typeof value === "number") return value;
      if (typeof value === "string") return parseInteger(value);
      if (typeof value === "boolean") return value ? 1 : 0;
      return null;
    }

    function render(template) {
      return renderTemplate(template, lookup, state.texts);
    }

    function measure(text, face, size, bold) {
      return metrics ? metrics(text, face, size, bold) : 0;
    }

    return {
      data, state, screen, item: item || null, lookup, lookupText, lookupNumber, render, measure,
    };
  }

  function operandValue(operand, ctx) {
    if (operand && typeof operand === "object" && hasOwn(operand, "value")) {
      return { present: true, value: ctx.lookup(operand.value) };
    }
    return { present: true, value: operand };
  }

  function valueEquals(leftPresent, left, rightPresent, right) {
    const leftMissing = !leftPresent || left === undefined || left === null;
    const rightMissing = !rightPresent || right === undefined || right === null;
    if (leftMissing && rightMissing) return true;
    if (leftMissing || rightMissing) {
      const other = leftMissing ? right : left;
      return typeof other === "string" && other === "";
    }
    if (typeof left === "number" && typeof right === "number") return left === right;
    if (typeof left === "boolean" && typeof right === "boolean") return left === right;
    if (typeof left === "string" && typeof right === "string") return left === right;
    if (typeof left === "number" && typeof right === "string") {
      return parseInteger(right) === left;
    }
    if (typeof left === "string" && typeof right === "number") {
      return parseInteger(left) === right;
    }
    return false;
  }

  function operandNumber(operand, ctx) {
    const result = operandValue(operand, ctx).value;
    if (typeof result === "number") return result;
    if (typeof result === "string") return parseInteger(result);
    if (typeof result === "boolean") return result ? 1 : 0;
    return null;
  }

  function evalCondition(condition, ctx) {
    if (hasOwn(condition, "all")) return condition.all.every((item) => evalCondition(item, ctx));
    if (hasOwn(condition, "any")) return condition.any.some((item) => evalCondition(item, ctx));
    let subjectBool = null;
    if (hasOwn(condition, "hovered")) {
      subjectBool = isHovered(ctx.state, condition.hovered);
    } else if (hasOwn(condition, "pressed")) {
      subjectBool = ctx.state.pressed === condition.pressed;
    } else if (hasOwn(condition, "focused")) {
      subjectBool = ctx.state.focused === condition.focused;
    }
    if (subjectBool !== null) {
      if (hasOwn(condition, "is")) {
        return typeof condition.is === "boolean" ? subjectBool === condition.is : false;
      }
      if (hasOwn(condition, "not")) {
        return typeof condition.not === "boolean" ? subjectBool !== condition.not : false;
      }
      if (hasOwn(condition, "more_than") || hasOwn(condition, "less_than") || hasOwn(condition, "empty")) {
        return subjectBool;
      }
      return false;
    }
    if (!hasOwn(condition, "value")) return false;
    const leftPresent = true;
    const left = ctx.lookup(condition.value);
    const leftMissing = left === undefined || left === null;
    if (hasOwn(condition, "is")) {
      const right = operandValue(condition.is, ctx);
      return valueEquals(!leftMissing || leftPresent, left, true, right.value);
    }
    if (hasOwn(condition, "not")) {
      const right = operandValue(condition.not, ctx);
      return !valueEquals(!leftMissing || leftPresent, left, true, right.value);
    }
    if (hasOwn(condition, "more_than")) {
      let l = null;
      if (typeof left === "number") l = left;
      else if (typeof left === "string") l = parseInteger(left);
      const r = operandNumber(condition.more_than, ctx);
      return l !== null && r !== null && l > r;
    }
    if (hasOwn(condition, "less_than")) {
      let l = null;
      if (typeof left === "number") l = left;
      else if (typeof left === "string") l = parseInteger(left);
      const r = operandNumber(condition.less_than, ctx);
      return l !== null && r !== null && l < r;
    }
    if (hasOwn(condition, "empty")) {
      let empty = false;
      if (left === undefined || left === null) empty = true;
      else if (typeof left === "string") empty = left === "";
      else if (Array.isArray(left)) empty = left.length === 0;
      else if (typeof left === "object") empty = Object.keys(left).length === 0;
      else empty = false;
      return empty === condition.empty;
    }
    return false;
  }

  function evalConditions(conditions, ctx) {
    return (conditions || []).every((condition) => evalCondition(condition, ctx));
  }

  function resolveElement(element, ctx) {
    if (!evalConditions(element.when, ctx)) return null;
    const resolved = copy(element);
    for (const itemCase of element.cases || []) {
      if (evalConditions(itemCase.when, ctx)) {
        for (const [key, value] of Object.entries(itemCase.fields || {})) {
          resolved[key] = copy(value);
        }
        break;
      }
    }
    if (resolved.hidden) return null;
    if (resolved.sprite && typeof resolved.sprite === "object" && hasOwn(resolved.sprite, "value")) {
      const value = ctx.lookupText(resolved.sprite.value);
      resolved.sprite = value === "" ? null : value;
    }
    if (resolved.color && typeof resolved.color === "object" && hasOwn(resolved.color, "value")) {
      const value = ctx.lookupText(resolved.color.value);
      resolved.color = value === "" ? null : value;
    }
    if (resolved.style && typeof resolved.style === "object" && hasOwn(resolved.style, "value")) {
      const value = ctx.lookupText(resolved.style.value);
      resolved.style = value === "" ? null : value;
    }
    if (resolved.alpha && typeof resolved.alpha === "object" && hasOwn(resolved.alpha, "value")) {
      const value = ctx.lookupNumber(resolved.alpha.value);
      if (value !== null) resolved.alpha = Math.max(0, Math.min(255, value));
    }
    if (resolved.width !== undefined && resolved.width !== null) {
      const value = numberRef(ctx, resolved.width);
      if (value !== null) resolved.rect[2] = value;
    }
    if (resolved.height !== undefined && resolved.height !== null) {
      const value = numberRef(ctx, resolved.height);
      if (value !== null) resolved.rect[3] = value;
    }
    return resolved;
  }

  function shiftOffset(element, ctx) {
    let x = 0;
    let y = 0;
    for (const rule of element.shift || []) {
      const value = ctx.lookupNumber(rule.value);
      const base = value === null ? rule.from : value;
      x += (base - rule.from) * rule.x;
      y += (base - rule.from) * rule.y;
    }
    return [Math.trunc(x), Math.trunc(y)];
  }

  function stringRef(ctx, value) {
    if (typeof value === "string") return value;
    if (value && typeof value === "object" && hasOwn(value, "value")) {
      return ctx.lookupText(value.value);
    }
    return "";
  }

  function numberRef(ctx, value) {
    if (typeof value === "number") return value;
    if (value && typeof value === "object" && hasOwn(value, "value")) {
      return ctx.lookupNumber(value.value);
    }
    return null;
  }

  function alphaValue(ctx, element) {
    const value = numberRef(ctx, element.alpha);
    return value === null ? 255 : value;
  }

  function defaultStyle(ctx) {
    return ctx.data.theme.default_style || {
      face: "", size: 0, color: "#000000", underline: false, bold: false,
    };
  }

  function styleForLabel(ctx, element) {
    const styleName = stringRef(ctx, element.style);
    const style = styleName ? ctx.data.theme.styles[styleName] : undefined;
    const fallback = defaultStyle(ctx);
    const base = style || fallback;
    const face = base.face;
    const size = element.size !== undefined && element.size !== null
      ? element.size
      : base.size;
    const colorName = element.color !== undefined && element.color !== null
      ? stringRef(ctx, element.color)
      : base.color;
    const color = resolveColor(ctx.data, colorName);
    const underline = element.underline !== undefined && element.underline !== null
      ? element.underline
      : base.underline;
    const bold = element.bold !== undefined && element.bold !== null
      ? element.bold
      : base.bold;
    return { face, size, color, underline, bold };
  }

  function chooseSprite(data, key, stateName) {
    const sprite = data.sprites[key];
    if (!sprite) return null;
    let rect = sprite.rect;
    if (stateName && sprite.states && hasOwn(sprite.states, stateName)) {
      rect = sprite.states[stateName];
    }
    return { sprite, rect };
  }

  function firstValuePosition(ctx, keys) {
    for (const [xKey, yKey] of keys) {
      const x = ctx.lookupNumber(xKey);
      const y = ctx.lookupNumber(yKey);
      if (x !== null && y !== null) return [x, y];
    }
    return null;
  }

  function followPosition(follow, width, height, ctx, origins) {
    const keys = follow.keys || [];
    let base = null;
    switch (follow.what) {
      case "pointer":
        base = ctx.state.pointer || firstValuePosition(ctx, keys);
        break;
      case "tile":
        base = ctx.state.tile || firstValuePosition(ctx, keys);
        break;
      case "part":
      case "entry": {
        const hovered = [];
        if (ctx.state.hovered) hovered.push(ctx.state.hovered);
        for (const hover of ctx.state.hovers || []) hovered.push(hover);
        for (const key of hovered) {
          if (origins.has(key)) {
            base = origins.get(key);
            break;
          }
          const hash = key.indexOf("#");
          if (hash >= 0) {
            const head = key.slice(0, hash);
            if (origins.has(head)) {
              base = origins.get(head);
              break;
            }
          }
        }
        if (!base) base = firstValuePosition(ctx, keys);
        break;
      }
      default:
        base = firstValuePosition(ctx, keys);
    }
    if (!base) return null;
    const offset = follow.offset || [0, 0];
    let x = base[0] + offset[0];
    let y = base[1] + offset[1];
    if (follow.flip) {
      if (x + width > follow.flip[0]) x = follow.flip[0] - width;
      if (y + height > follow.flip[1]) y = follow.flip[1] - height;
    }
    if (follow.inside) {
      const maxX = follow.inside[0] + follow.inside[2] - width;
      const maxY = follow.inside[1] + follow.inside[3] - height;
      x = Math.max(follow.inside[0], Math.min(x, Math.max(follow.inside[0], maxX)));
      y = Math.max(follow.inside[1], Math.min(y, Math.max(follow.inside[1], maxY)));
    }
    return [x, y];
  }

  function wrapParagraph(paragraph, wrapWidth, style, ctx, lines) {
    const measure = (text) => ctx.measure(text, style.face, style.size, style.bold);
    if (paragraph === "") {
      lines.push("");
      return;
    }
    if (measure(paragraph) <= wrapWidth) {
      lines.push(paragraph);
      return;
    }
    const chars = Array.from(paragraph);
    let start = 0;
    while (start < chars.length) {
      let end = start;
      let width = 0;
      while (end < chars.length) {
        width += measure(chars[end]);
        end++;
        if (width >= wrapWidth) break;
      }
      if (end >= chars.length) {
        lines.push(chars.slice(start, end).join(""));
        break;
      }
      let split = end;
      for (let index = end - 1; index >= start; index--) {
        if (chars[index] === " ") {
          split = index + 1;
          break;
        }
      }
      lines.push(chars.slice(start, split).join(""));
      start = split;
      while (start < chars.length && chars[start] === " ") start++;
      if (start >= chars.length) break;
    }
  }

  function stateRefName(ctx, value) {
    if (value === undefined || value === null) return null;
    if (typeof value === "string") return value;
    if (typeof value === "object" && hasOwn(value, "value")) return ctx.lookupText(value.value);
    return String(value);
  }

  function templateIsContent(template) {
    const parsed = parseTemplate(template);
    return !parsed.error && parsed.parts.some((part) => part.kind === "value");
  }

  function drawTextLines(element, resolved, ctx, output, x, y, template, listEntry) {
    const style = styleForLabel(ctx, resolved);
    const content = templateIsContent(template);
    let text = ctx.render(template);
    if (ctx.item && ctx.item["item.link"] === true && text.startsWith("*")) {
      text = text.slice(1);
    }
    if (text === "") return;
    const align = resolved.align || "left";
    const lineHeight = resolved.line_height !== undefined && resolved.line_height !== null
      ? resolved.line_height
      : 16;
    const maxLines = resolved.max_lines !== undefined && resolved.max_lines !== null
      ? Math.max(0, resolved.max_lines)
      : Number.MAX_SAFE_INTEGER;
    let lines = [];
    if (resolved.wrap !== undefined && resolved.wrap !== null) {
      if (resolved.wrap > 0) {
        for (const paragraph of text.split("\n")) {
          wrapParagraph(paragraph, resolved.wrap, style, ctx, lines);
        }
      } else {
        lines = text.split("\n");
      }
    } else {
      lines = text.split("\n");
    }
    lines = lines.slice(0, maxLines);
    lines.forEach((line, index) => {
      if (line === "" && (resolved.wrap === undefined || resolved.wrap === null) && index > 0) {
        return;
      }
      output.push({
        kind: "text",
        element: element.id,
        list_entry: listEntry,
        clip: null,
        text: line,
        face: style.face,
        size: style.size,
        color: style.color,
        alpha: alphaValue(ctx, resolved),
        underline: style.underline,
        bold: style.bold,
        content,
        x,
        y: y + index * lineHeight,
        width: resolved.rect[2],
        height: resolved.rect[3],
        align,
      });
    });
    void element;
  }

  function passwordStrength(text) {
    const chars = Array.from(text);
    const length = chars.length;
    let strength = length > 6 ? length - 6 : 0;
    let kinds = 0;
    const hasUpper = chars.some((ch) => ch >= "A" && ch <= "Z");
    if (hasUpper) strength += 1;
    const hasLower = chars.some((ch) => ch >= "a");
    if (hasLower) strength += 1;
    const digitCount = chars.filter((ch) => ch >= "0" && ch <= "9").length;
    if (digitCount >= 1) {
      strength += 1;
      kinds += 1;
    }
    if (hasUpper) kinds += 1;
    if (hasLower) kinds += 1;
    const symbolCount = chars.filter((ch) => "!_+-*^@&".includes(ch)).length;
    if (symbolCount >= 1) {
      strength += 1;
      kinds += 1;
    }
    if (kinds <= 1 && strength > 5) strength = 5;
    if (kinds <= 2) {
      const cap = length >= 16 ? 7 : 6;
      if (cap < strength) strength = cap;
    }
    if (kinds >= 4) strength += 1;
    return Math.min(strength, 10);
  }

  function roundRectInset(row, cornerWidth, cornerHeight) {
    const insets = [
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
    ];
    if (cornerWidth === cornerHeight && cornerWidth >= 0 && cornerWidth < insets.length) {
      const rowInsets = insets[cornerWidth];
      if (row < 0 || row >= rowInsets.length || rowInsets[row] < 0) return 0;
      return rowInsets[row];
    }
    const radiusX = cornerWidth / 2.0;
    const radiusY = cornerHeight / 2.0;
    const nearEdge = row + 0.5;
    if (nearEdge >= radiusY || radiusY <= 0.0) return 0;
    const t = (radiusY - nearEdge) / radiusY;
    return Math.trunc(radiusX * (1.0 - Math.sqrt(Math.max(0.0, 1.0 - t * t))) + 0.5);
  }

  function drawRoundedFrame(element, resolved, ctx, output, x, y, width, height, rounded,
    fill, line, listEntry) {
    if (width <= 0 || height <= 0) return;
    const alpha = alphaValue(ctx, resolved);
    const pushFill = (rect, color) => {
      if (rect[2] <= 0 || rect[3] <= 0) return;
      output.push({
        kind: "fill",
        element: element.id,
        list_entry: listEntry,
        clip: null,
        rect,
        color,
        alpha,
      });
    };
    const inset = (row) => roundRectInset(row, rounded.radius[0], rounded.radius[1]);
    for (let row = 0; row < height; row++) {
      const current = inset(Math.min(row, height - 1 - row));
      const rowWidth = width - 2 * current;
      if (rowWidth <= 0) continue;
      pushFill([x + current, y + row, rowWidth, 1], fill);
      if (row === 0 || row === height - 1) {
        pushFill([x + current, y + row, rowWidth, 1], line);
        continue;
      }
      const nearer = inset(row < height - 1 - row ? row - 1 : row + 1);
      const penWidth = Math.max(nearer - 1 - current, 0) + 1;
      pushFill([x + current, y + row, penWidth, 1], line);
      pushFill([x + width - current - penWidth, y + row, penWidth, 1], line);
    }
    if (rounded.inner_line) {
      const color = resolveColor(ctx.data, rounded.inner_line);
      pushFill([x + 1, y + 1, width - 2, 1], color);
      pushFill([x + 1, y + 1, 1, height], color);
    }
  }

  function editLook(ctx, resolved) {
    const looks = ctx.data.theme.edit_look || {};
    const lookName = resolved.look || "standard";
    return looks[lookName] || looks.standard || null;
  }

  function drawEditStrength(element, resolved, ctx, output, x, y, width, height, strength,
    listEntry, textValue) {
    const alpha = alphaValue(ctx, resolved);
    const drawPart = (key, partX, partY, src, destWidth, destHeight, level) => {
      const sprite = ctx.data.sprites[key];
      if (!sprite) return;
      output.push({
        kind: "sprite",
        element: element.id,
        list_entry: listEntry,
        clip: null,
        file: sprite.file,
        graphic: sprite.graphic,
        src,
        x: partX,
        y: partY,
        width: destWidth,
        height: destHeight,
        transparent: sprite.transparent,
        alpha: level,
        sprite_key: key,
        state: null,
        frame: 0,
        slices: null,
      });
    };
    const sprite = ctx.data.sprites[strength.sprite];
    if (sprite) {
      drawPart(strength.sprite,
        x + width + strength.place[0], y + strength.place[1],
        sprite.rect.slice(), sprite.rect[2], sprite.rect[3], strength.alpha);
    }
    const back = ctx.data.sprites[strength.back];
    if (back) {
      drawPart(strength.back,
        x + width + strength.back_place[0], y + height + strength.back_place[1],
        back.rect.slice(), back.rect[2], back.rect[3], alpha);
    }
    const level = passwordStrength(textValue);
    const fill = ctx.data.sprites[strength.fill];
    if (fill) {
      const row = Math.max(0, Math.min(5, Math.trunc(level / 2)));
      const fillWidth = strength.fill_step * level;
      drawPart(strength.fill,
        x + width + strength.fill_place[0], y + height + strength.fill_place[1],
        [fill.rect[0], fill.rect[1] + 2 * row, fillWidth, 1],
        fillWidth, 1, alpha);
    }
  }

  function drawEdit(element, resolved, ctx, output, x, y, listEntry) {
    const width = resolved.rect[2];
    const height = resolved.rect[3];
    const alpha = alphaValue(ctx, resolved);
    const look = editLook(ctx, resolved);
    const textOffset = look && look.text_offset ? look.text_offset : [5, 3];
    if (look) {
      if (look.rounded) {
        const fill = resolveColor(ctx.data, look.rounded.fill);
        const line = resolveColor(ctx.data, look.rounded.line);
        drawRoundedFrame(element, resolved, ctx, output, x, y, width, height,
          look.rounded, fill, line, listEntry);
      } else {
        if (look.body) {
          const sprite = ctx.data.sprites[look.body];
          if (sprite) {
            const boxWidth = Math.min(width, sprite.rect[2] + 3) - 3;
            if (boxWidth > 0) {
              output.push({
                kind: "sprite",
                element: element.id,
                list_entry: listEntry,
                clip: null,
                file: sprite.file,
                graphic: sprite.graphic,
                src: [sprite.rect[0], sprite.rect[1], boxWidth, sprite.rect[3]],
                x,
                y,
                width: boxWidth,
                height: sprite.rect[3],
                transparent: sprite.transparent,
                alpha,
                sprite_key: look.body,
                state: null,
                frame: 0,
                slices: null,
              });
            }
          }
        }
        if (look.end) {
          const sprite = ctx.data.sprites[look.end];
          if (sprite) {
            output.push({
              kind: "sprite",
              element: element.id,
              list_entry: listEntry,
              clip: null,
              file: sprite.file,
              graphic: sprite.graphic,
              src: sprite.rect.slice(),
              x: x + width - 3,
              y,
              width: sprite.rect[2],
              height: sprite.rect[3],
              transparent: sprite.transparent,
              alpha,
              sprite_key: look.end,
              state: null,
              frame: 0,
              slices: null,
            });
          }
        }
      }
    }
    const textValue = resolved.value ? ctx.lookupText(resolved.value) : "";
    const masked = resolved.password ? "*".repeat(Array.from(textValue).length) : textValue;
    const style = styleForLabel(ctx, resolved);
    const strength = resolved.strength && look ? look.strength : null;
    if (strength) {
      drawEditStrength(element, resolved, ctx, output, x, y, width, height,
        strength, listEntry, textValue);
    }
    output.push({
      kind: "text",
      element: element.id,
      list_entry: listEntry,
      clip: null,
      text: masked,
      face: style.face,
      size: style.size,
      color: style.color,
      alpha,
      underline: style.underline,
      bold: style.bold,
      content: true,
      x: x + textOffset[0],
      y: y + textOffset[1],
      width: width - 8,
      height,
      align: "left",
    });
    if (strength) {
      const level = passwordStrength(textValue);
      let index = level <= 4 ? 0 : level <= 6 ? 1 : level <= 9 ? 2 : 3;
      const words = strength.words || [];
      const colors = strength.colors || [];
      index = Math.min(index, Math.max(0, words.length - 1));
      const word = words.length > index ? words[index] : "weak";
      const wordColor = colors.length > index
        ? resolveColor(ctx.data, colors[index])
        : style.color;
      output.push({
        kind: "text",
        element: element.id,
        list_entry: listEntry,
        clip: null,
        text: word,
        face: style.face,
        size: style.size,
        color: wordColor,
        alpha,
        underline: style.underline,
        bold: style.bold,
        content: false,
        x: x + width + strength.words_place[0],
        y: y + strength.words_place[1],
        width: 0,
        height: 0,
        align: "center",
      });
    }
  }

  function drawCreditsSpecial(element, resolved, ctx, output, listEntry) {
    const settings = resolved.settings || {};
    const source = typeof settings.source === "string" ? settings.source : null;
    if (!source) return;
    const rows = ctx.lookup(source);
    if (!Array.isArray(rows)) return;
    const styles = settings.styles && typeof settings.styles === "object" ? settings.styles : {};
    const nameIndent = typeof settings.name_indent === "number" ? settings.name_indent : 0;
    const baseX = resolved.rect[0];
    for (const row of rows) {
      if (!row || typeof row !== "object") continue;
      const get = (key) => (hasOwn(row, key) ? row[key] : row[key.replace(/^item\./, "")]);
      const text = get("item.text") ?? get("text") ?? "";
      const styleKey = get("item.style") ?? get("style") ?? "n";
      const y = get("item.y") ?? get("y") ?? 0;
      const styleName = typeof styles[styleKey] === "string" ? styles[styleKey] : "";
      const style = ctx.data.theme.styles[styleName];
      if (!style) continue;
      const indent = styleKey === "n" || styleKey === "s" ? nameIndent : 0;
      output.push({
        kind: "text",
        element: element.id,
        list_entry: listEntry,
        clip: null,
        text: typeof text === "string" ? text : String(text),
        face: style.face,
        size: style.size,
        color: resolveColor(ctx.data, style.color),
        alpha: alphaValue(ctx, resolved),
        underline: style.underline,
        bold: style.bold,
        content: true,
        x: baseX + indent,
        y,
        width: 0,
        height: 0,
        align: "left",
      });
      if (styleKey === "t" && settings.title_underline && typeof settings.title_underline === "object") {
        const underline = settings.title_underline;
        const number = (key) => {
          const value = underline[key];
          if (typeof value === "number") return value;
          if (typeof value === "string") {
            const parsed = parseInteger(value);
            return parsed === null ? 0 : parsed;
          }
          return 0;
        };
        const color = typeof underline.color === "string"
          ? resolveColor(ctx.data, underline.color)
          : "#000000";
        const rect = [number("x"), y + number("dy"), number("width"), number("height")];
        if (rect[2] > 0 && rect[3] > 0) {
          output.push({
            kind: "fill",
            element: element.id,
            list_entry: listEntry,
            clip: null,
            rect,
            color,
            alpha: alphaValue(ctx, resolved),
          });
        }
      }
    }
  }

  function resolveSpecialSettings(settings, ctx) {
    const out = copy(settings || {});
    for (const [key, value] of Object.entries(out)) {
      if (typeof value !== "string") continue;
      const number = ctx.lookupNumber(value);
      if (number !== null) {
        out[key] = number;
        continue;
      }
      const looked = ctx.lookup(value);
      if (Array.isArray(looked)) {
        out[key] = looked.map((item) => {
          if (typeof item === "number") return item;
          if (item && typeof item === "object") {
            const offset = hasOwn(item, "item.offset") ? item["item.offset"] : item.offset;
            return typeof offset === "number" ? offset : 0;
          }
          return 0;
        });
        continue;
      }
      if (looked !== undefined && looked !== null) {
        out[key] = ctx.lookupText(value);
      }
    }
    return out;
  }

  function drawSpecial(element, resolved, ctx, output, x, y, listEntry) {
    const name = resolved.special || "";
    if (name === "credits-scroll") {
      const itemResolved = copy(resolved);
      itemResolved.rect = [x, y, resolved.rect[2], resolved.rect[3]];
      drawCreditsSpecial(element, itemResolved, ctx, output, listEntry);
      return;
    }
    const settings = resolveSpecialSettings(resolved.settings, ctx);
    output.push({
      kind: "special",
      element: element.id,
      list_entry: listEntry,
      clip: null,
      name,
      rect: [x, y, resolved.rect[2], resolved.rect[3]],
      settings,
    });
  }

  function pushHitArea(hits, element, resolved, ctx, rect, shape, listEntry, part, hoverRect) {
    const clickable =
      ["area", "button", "list", "edit", "toggle", "scrollbar", "slider"].includes(resolved.kind) ||
      resolved.action != null ||
      resolved.right_action != null ||
      resolved.double_action != null ||
      (resolved.drop && resolved.drop.length > 0) ||
      resolved.drag != null ||
      resolved.hint != null ||
      resolved.tooltip != null ||
      resolved.hit != null ||
      resolved.hover_hit != null ||
      resolved.hit_shape != null;
    if (!clickable) return;
    const statusMessage = resolved.hint != null ? statusMessageText(ctx, resolved.hint) : null;
    hits.push({
      element: resolved.id,
      screen: ctx.screen.key,
      rect,
      hover_rect: hoverRect || null,
      shape,
      action: resolved.action,
      right_action: resolved.right_action,
      double_action: resolved.double_action,
      hint: resolved.hint,
      status_message: statusMessage,
      tooltip: resolved.tooltip,
      sound: resolved.sound,
      drag: resolved.drag,
      drop: resolved.drop || [],
      list_entry: listEntry,
      part,
    });
  }

  function statusMessageText(ctx, hint) {
    const message = ctx.data.messages.messages[hint];
    if (!message) return ctx.render(hint);
    if (message.when && message.when.length && !evalConditions(message.when, ctx)) return "";
    const text = ctx.render(message.text);
    if (message.category && ctx.data.messages.categories[message.category]) {
      const category = ctx.data.messages.categories[message.category];
      return "[ " + ctx.render(category.label) + " ] " + text;
    }
    return text;
  }

  function hitRect(resolved, x, y, parentOrigin) {
    if (resolved.hit) {
      return [
        parentOrigin[0] + resolved.hit[0],
        parentOrigin[1] + resolved.hit[1],
        resolved.hit[2],
        resolved.hit[3],
      ];
    }
    return [x, y, resolved.rect[2], resolved.rect[3]];
  }

  function defaultPictureKind() {
    return {
      graphic: 0,
      multiply: 1,
      add: 0,
      frames: 1,
      frame_width: null,
      crop: null,
      anchor: null,
      view: null,
      fit: null,
      trim_step: 20,
      trim_every: 50,
      trim_steps: 3,
    };
  }

  function pictureRuleFor(ctx, resolved) {
    const name = resolved.picture_kind || "item-icon";
    const kinds = ctx.data.theme.picture_kind || {};
    return kinds[name] || defaultPictureKind();
  }

  function drawNormalElement(element, resolved, ctx, output, hits, x, y, parentOrigin, listEntry) {
    const pushSprite = (spriteKey, sprite, source, px, py, width, height, stateName, frame,
      alpha, slices = null) => {
      if (width <= 0 || height <= 0 || source[2] <= 0 || source[3] <= 0) return;
      output.push({
        kind: "sprite",
        element: element.id,
        list_entry: listEntry,
        clip: null,
        file: sprite.file,
        graphic: sprite.graphic,
        src: source.slice(),
        x: px,
        y: py,
        width,
        height,
        transparent: sprite.transparent,
        alpha,
        sprite_key: spriteKey,
        state: stateName,
        frame,
        slices: slices ? slices.slice() : null,
      });
    };
    if (resolved.kind === "fill") {
      const color = resolveColor(ctx.data, stringRef(ctx, resolved.color));
      output.push({
        kind: "fill",
        element: element.id,
        list_entry: listEntry,
        clip: null,
        rect: [x, y, resolved.rect[2], resolved.rect[3]],
        color,
        alpha: alphaValue(ctx, resolved),
      });
    } else if (resolved.kind === "image" || resolved.kind === "button" || resolved.kind === "toggle") {
      const spriteKey = stringRef(ctx, resolved.sprite);
      let stateName = stateRefName(ctx, resolved.state);
      if (resolved.kind === "toggle") {
        const value = resolved.value ? ctx.lookup(resolved.value) : false;
        let on = false;
        if (typeof value === "boolean") on = value;
        else if (typeof value === "string") on = value === "on" || value === "true";
        else if (typeof value === "number") on = value !== 0;
        stateName = on ? "on" : "off";
      }
      if (stateName === null) {
        const sprite = ctx.data.sprites[spriteKey];
        if (isHoveredExact(ctx.state, resolved.id)) {
          if (sprite && sprite.states && hasOwn(sprite.states, "hover")) stateName = "hover";
        } else if (ctx.state.pressed === resolved.id) {
          if (sprite && sprite.states && hasOwn(sprite.states, "pressed")) stateName = "pressed";
        }
      }
      const chosen = chooseSprite(ctx.data, spriteKey, stateName);
      if (chosen) {
        const { sprite, rect } = chosen;
        let source = rect.slice();
        let frame = 0;
        let drawable = true;
        if (sprite.frames && resolved.frame !== undefined && resolved.frame !== null) {
          const requested = numberRef(ctx, resolved.frame);
          const value = requested === null ? 0 : requested;
          const count = Math.max(1, sprite.frames.count);
          if (value < 0 || value >= count) drawable = false;
          else {
            frame = value;
            source[0] += frame * sprite.frames.step[0];
            source[1] += frame * sprite.frames.step[1];
          }
        }
        if (drawable) {
          const ninePart = Array.isArray(sprite.slices);
          const dstWidth = (resolved.width !== undefined && resolved.width !== null) || ninePart
            ? resolved.rect[2]
            : rect[2];
          const dstHeight = (resolved.height !== undefined && resolved.height !== null) ||
            resolved.grow || ninePart
            ? resolved.rect[3]
            : rect[3];
          const alpha = alphaValue(ctx, resolved);
          if (!ninePart) {
            if (resolved.width !== undefined && resolved.width !== null) {
              source[2] = Math.min(source[2], resolved.rect[2]);
            }
            if (resolved.height !== undefined && resolved.height !== null) {
              source[3] = Math.min(source[3], resolved.rect[3]);
            }
          }
          const slices = ninePart && (dstWidth !== source[2] || dstHeight !== source[3])
            ? sprite.slices
            : null;
          pushSprite(spriteKey, sprite, source, x, y, dstWidth, dstHeight,
            stateName, frame, alpha, slices);
        }
      }
    } else if (resolved.kind === "label") {
      drawTextLines(element, resolved, ctx, output, x, y, resolved.text || "", listEntry);
    } else if (resolved.kind === "edit") {
      drawEdit(element, resolved, ctx, output, x, y, listEntry);
    } else if (resolved.kind === "picture") {
      const key = resolved.value || "";
      let value = ctx.lookup(key);
      if (value === undefined || value === null) {
        value = ctx.data.sprites[key] ? key : "";
      }
      const align = resolved.align || "top-left";
      const stateName = stateRefName(ctx, resolved.state);
      let drawn = false;
      if (typeof value === "string") {
        if (value === "") drawn = true;
        else {
          const chosen = chooseSprite(ctx.data, value, stateName);
          if (chosen) {
            const { sprite, rect } = chosen;
            let source = rect.slice();
            let frame = 0;
            let drawable = true;
            if (sprite.frames && resolved.frame !== undefined && resolved.frame !== null) {
              const requested = numberRef(ctx, resolved.frame);
              const frameValue = requested === null ? 0 : requested;
              const count = Math.max(1, sprite.frames.count);
              if (frameValue < 0 || frameValue >= count) drawable = false;
              else {
                frame = frameValue;
                source[0] += frame * sprite.frames.step[0];
                source[1] += frame * sprite.frames.step[1];
              }
            }
            if (drawable) {
              let px = x;
              let py = y;
              if (align === "center") {
                px = x + Math.trunc((resolved.rect[2] - rect[2]) / 2);
                py = y + Math.trunc((resolved.rect[3] - rect[3]) / 2);
              }
              output.push({
                kind: "sprite",
                element: element.id,
                list_entry: listEntry,
                clip: null,
                file: sprite.file,
                graphic: sprite.graphic,
                src: source,
                x: px,
                y: py,
                width: rect[2],
                height: rect[3],
                transparent: sprite.transparent,
                alpha: alphaValue(ctx, resolved),
                sprite_key: value,
                state: stateName,
                frame,
                slices: null,
              });
            }
            drawn = true;
          }
        }
      }
      if (!drawn) {
        const picture = pictureRuleFor(ctx, resolved);
        const frame = resolved.frame !== undefined && resolved.frame !== null
          ? (numberRef(ctx, resolved.frame) ?? 0)
          : 0;
        if (picture.frames > 0 && frame >= 0 && frame < picture.frames) {
          output.push({
            kind: "graphic",
            element: element.id,
            list_entry: listEntry,
            clip: null,
            key,
            value: copy(value),
            rect: [x, y, resolved.rect[2], resolved.rect[3]],
            align,
            alpha: alphaValue(ctx, resolved),
            picture: copy(picture),
            frame,
          });
        }
      }
    } else if (resolved.kind === "bar") {
      const value = resolved.value ? (ctx.lookupNumber(resolved.value) ?? 0) : 0;
      const max = resolved.max !== undefined && resolved.max !== null
        ? (numberRef(ctx, resolved.max) ?? 0)
        : DEFAULT_BAR_MAX;
      const length = resolved.length !== undefined && resolved.length !== null
        ? resolved.length
        : resolved.rect[2];
      let drawn = max > 0
        ? Math.max(0, Math.min(length, Math.trunc((length * value) / max)))
        : 0;
      if (resolved.segments && resolved.segments > 0) {
        const step = Math.max(length / resolved.segments, 1.0);
        drawn = Math.trunc(Math.floor(drawn / step) * step);
      }
      const alpha = alphaValue(ctx, resolved);
      if (resolved.bar_background) {
        const chosen = chooseSprite(ctx.data, resolved.bar_background, null);
        if (chosen) {
          const { sprite, rect } = chosen;
          output.push({
            kind: "sprite",
            element: element.id,
            list_entry: listEntry,
            clip: null,
            file: sprite.file,
            graphic: sprite.graphic,
            src: rect.slice(),
            x,
            y,
            width: resolved.rect[2],
            height: resolved.rect[3],
            transparent: sprite.transparent,
            alpha,
            sprite_key: resolved.bar_background,
            state: null,
            frame: 0,
            slices: null,
          });
        }
      }
      let direction = "right";
      if (typeof resolved.direction === "string") {
        direction = resolved.direction;
      } else if (resolved.direction && typeof resolved.direction === "object" &&
                 hasOwn(resolved.direction, "value")) {
        const text = ctx.lookupText(resolved.direction.value);
        if (["left", "right", "up", "down"].includes(text)) direction = text;
        else direction = text;
      }
      let color = resolveColor(ctx.data, stringRef(ctx, resolved.color));
      if (Array.isArray(resolved.bar_colors) && resolved.bar_colors.length) {
        const percent = max > 0 ? Math.trunc((value * DEFAULT_BAR_MAX) / max) : 0;
        const band = resolved.bar_colors.find((entry) => percent < entry.below);
        if (band) color = resolveColor(ctx.data, stringRef(ctx, band.color));
      }
      const spriteKey = resolved.sprite != null ? stringRef(ctx, resolved.sprite) : null;
      const chosen = spriteKey ? chooseSprite(ctx.data, spriteKey, null) : null;
      if (chosen) {
        const { sprite, rect } = chosen;
        if (drawn > 0) {
          const width = Math.min(drawn, rect[2]);
          const height = Math.min(drawn, rect[3]);
          let sx;
          let sy;
          let dw;
          let dh;
          let px;
          let py;
          if (direction === "left") {
            sx = rect[0];
            sy = rect[1];
            dw = width;
            dh = rect[3];
            px = x + length - width;
            py = y;
          } else if (direction === "up") {
            sx = rect[0];
            sy = rect[1] + rect[3] - height;
            dw = rect[2];
            dh = height;
            px = x;
            py = y + length - height;
          } else if (direction === "down") {
            sx = rect[0];
            sy = rect[1];
            dw = rect[2];
            dh = height;
            px = x;
            py = y;
          } else {
            sx = rect[0];
            sy = rect[1];
            dw = width;
            dh = rect[3];
            px = x;
            py = y;
          }
          output.push({
            kind: "sprite",
            element: element.id,
            list_entry: listEntry,
            clip: null,
            file: sprite.file,
            graphic: sprite.graphic,
            src: [sx, sy, dw, dh],
            x: px,
            y: py,
            width: dw,
            height: dh,
            transparent: sprite.transparent,
            alpha,
            sprite_key: spriteKey,
            state: null,
            frame: 0,
            slices: null,
          });
        }
      } else if (drawn > 0) {
        let rect;
        if (direction === "left") rect = [x + length - drawn, y, drawn, resolved.rect[3]];
        else if (direction === "up") rect = [x, y + length - drawn, resolved.rect[2], drawn];
        else if (direction === "down") rect = [x, y, resolved.rect[2], drawn];
        else rect = [x, y, drawn, resolved.rect[3]];
        output.push({
          kind: "fill",
          element: element.id,
          list_entry: listEntry,
          clip: null,
          rect,
          color,
          alpha,
        });
      }
    } else if (resolved.kind === "figure") {
      const key = resolved.value || "";
      const value = ctx.lookup(key) ?? {};
      let direction = 0;
      if (resolved.direction !== undefined && resolved.direction !== null) {
        if (typeof resolved.direction === "number") direction = resolved.direction;
        else if (typeof resolved.direction === "string") direction = resolved.direction;
        else if (typeof resolved.direction === "object" && hasOwn(resolved.direction, "value")) {
          direction = ctx.lookup(resolved.direction.value) ?? 0;
        }
      }
      output.push({
        kind: "figure",
        element: element.id,
        list_entry: listEntry,
        clip: null,
        value: copy(value),
        direction: copy(direction),
        pose: resolved.pose || "standing",
        rect: [x, y, resolved.rect[2], resolved.rect[3]],
      });
    } else if (resolved.kind === "special") {
      drawSpecial(element, resolved, ctx, output, x, y, listEntry);
    }
    const hoverRect = resolved.hover_hit
      ? [
        parentOrigin[0] + resolved.hover_hit[0],
        parentOrigin[1] + resolved.hover_hit[1],
        resolved.hover_hit[2],
        resolved.hover_hit[3],
      ]
      : null;
    if (resolved.hit_shape) {
      const absolute = resolved.hit_shape.map((point) => [
        parentOrigin[0] + point[0],
        parentOrigin[1] + point[1],
      ]);
      pushHitArea(hits, element, resolved, ctx, [0, 0, 0, 0], absolute, listEntry, null, hoverRect);
    } else {
      pushHitArea(hits, element, resolved, ctx,
        hitRect(resolved, x, y, parentOrigin), null, listEntry, null, hoverRect);
    }
  }

  function rowFieldNumber(row, key) {
    if (!row || typeof row !== "object" || Array.isArray(row)) return null;
    let value = hasOwn(row, key) ? row[key] : row[key.replace(/^item\./, "")];
    if (value === undefined) value = row[key.replace(/^item\./, "")];
    return typeof value === "number" ? value : null;
  }

  function listCellHeight(list, row, ctx, fallback) {
    if (list.cell_height === undefined || list.cell_height === null) return fallback;
    if (typeof list.cell_height === "number") return list.cell_height;
    if (typeof list.cell_height === "object" && hasOwn(list.cell_height, "value")) {
      const key = list.cell_height.value;
      const fromRow = rowFieldNumber(row, key);
      if (fromRow !== null) return fromRow;
      const fromValue = ctx.lookupNumber(key);
      return fromValue !== null ? fromValue : fallback;
    }
    return fallback;
  }

  function visibleEntries(list, ctx) {
    const source = list.source ? ctx.lookup(list.source) : null;
    const rows = Array.isArray(source) ? source : [];
    const count = rows.length;
    const visibleRows = Math.max(0, list.rows !== undefined && list.rows !== null ? list.rows : count);
    const columns = Math.max(0, list.columns !== undefined && list.columns !== null ? list.columns : 1);
    const cell = list.cell || [0, 0];
    const flow = list.flow || "down";
    if (list.places && hasOwn(list.places, String(count))) {
      const positions = list.places[String(count)];
      const limit = Math.max(positions.length, visibleRows * columns);
      const entries = [];
      for (let index = 0; index < count && index < limit; index++) {
        const pos = positions[index] || [0, 0];
        entries.push([index, [pos[0], pos[1]]]);
      }
      return { rows: [], entries, count };
    }
    const scroll = ctx.lookupNumber(ctx.screen.key + ".scroll");
    const topRow = Math.max(0, scroll === null ? 0 : scroll);
    const visibleCount = visibleRows * Math.max(columns, 1);
    const start = topRow * Math.max(columns, 1);
    const entries = [];
    if (flow === "inventory") {
      for (let index = 0; index < rows.length; index++) {
        const row = rows[index];
        const colCoord = rowFieldNumber(row, "item.column");
        const rowCoord = rowFieldNumber(row, "item.row");
        let col;
        let absRow;
        if (colCoord !== null && rowCoord !== null) {
          col = Math.max(0, colCoord);
          absRow = Math.max(0, rowCoord);
        } else {
          if (index < start) continue;
          const slot = index - start;
          if (slot >= visibleCount) break;
          const cols = Math.max(columns, 1);
          col = slot % cols;
          absRow = Math.trunc(slot / cols) + topRow;
        }
        if (absRow < topRow || absRow >= topRow + visibleRows) continue;
        const rowInView = absRow - topRow;
        entries.push([index, [col * cell[0], rowInView * cell[1]]]);
        if (entries.length >= visibleCount) break;
      }
      return { rows, entries, count };
    }
    if (flow === "down" && list.cell_height !== undefined && list.cell_height !== null) {
      const cols = Math.max(columns, 1);
      const columnY = new Array(Math.max(1, cols)).fill(0);
      for (let slot = 0; slot < visibleCount; slot++) {
        const index = start + slot;
        if (index >= count) break;
        const col = visibleRows > 0 ? Math.trunc(slot / visibleRows) : slot % cols;
        while (columnY.length <= col) columnY.push(0);
        const height = listCellHeight(list, rows[index], ctx, cell[1]);
        entries.push([index, [col * cell[0], columnY[col]]]);
        columnY[col] += height;
      }
      return { rows, entries, count };
    }
    for (let slot = 0; slot < visibleCount; slot++) {
      const index = start + slot;
      if (index >= count) break;
      let col;
      let row;
      if (flow === "down" && visibleRows > 0) {
        col = Math.trunc(slot / visibleRows);
        row = slot % visibleRows;
      } else {
        const cols = Math.max(columns, 1);
        col = slot % cols;
        row = Math.trunc(slot / cols);
      }
      entries.push([index, [col * cell[0], row * cell[1]]]);
    }
    return { rows, entries, count };
  }

  function rowMap(row, index, hovered) {
    const map = row && typeof row === "object" && !Array.isArray(row) ? copy(row) : {};
    map["item.index"] = index;
    map["item.hovered"] = hovered;
    if (!hasOwn(map, "item.selected")) map["item.selected"] = false;
    return map;
  }

  function listEntries(resolved, ctx) {
    const { rows, entries } = visibleEntries(resolved, ctx);
    return entries.map(([index, place]) => {
      let row = rows[index];
      if (row === undefined && resolved.source) {
        const source = ctx.lookup(resolved.source);
        if (Array.isArray(source) && index < source.length) row = source[index];
      }
      return { index, place, row: row === undefined ? {} : row };
    });
  }

  function scrollbarThumbOffset(travel, count, visible, topRow) {
    if (count <= visible || visible === 0 || travel <= 0) return 0;
    const maxTop = count - visible;
    const top = Math.max(0, Math.min(topRow, maxTop));
    const ratio = top / maxTop;
    return Math.trunc(travel * ratio);
  }

  function scrollbarDraw(element, resolved, ctx, output, hits, parentOrigin, listEntry) {
    const target = resolved.target || "";
    const targetElement = ctx.screen.elements.find((candidate) => candidate.id === target);
    let listRows = 0;
    let visibleRows = 0;
    if (targetElement) {
      const source = targetElement.source ? ctx.lookup(targetElement.source) : null;
      const rows = Array.isArray(source) ? source : [];
      listRows = rows.length;
      visibleRows = Math.max(
        0,
        targetElement.rows !== undefined && targetElement.rows !== null ? targetElement.rows : rows.length,
      );
    }
    const topRowRaw = ctx.lookupNumber(ctx.screen.key + ".scroll");
    const topRow = topRowRaw === null ? 0 : topRowRaw;
    const travel = resolved.travel !== undefined && resolved.travel !== null ? resolved.travel : 0;
    let thumbOffset = null;
    if (resolved.position !== undefined && resolved.position !== null) {
      const value = numberRef(ctx, resolved.position);
      if (value !== null) thumbOffset = value;
    }
    if (thumbOffset === null) {
      thumbOffset = scrollbarThumbOffset(travel, listRows, visibleRows, topRow);
    }
    const drawPart = (partName, part, offsetY, active) => {
      if (!part) return;
      const partHovered =
        isHoveredExact(ctx.state, resolved.id + "#" + partName) ||
        isHoveredExact(ctx.state, resolved.id + ":" + partName) ||
        (active && isHoveredExact(ctx.state, resolved.id));
      let stateName = null;
      if (partHovered) {
        const sprite = ctx.data.sprites[part.sprite];
        if (sprite && sprite.states && hasOwn(sprite.states, "hover")) stateName = "hover";
      }
      const chosen = chooseSprite(ctx.data, part.sprite, stateName);
      if (chosen) {
        const { sprite, rect } = chosen;
        output.push({
          kind: "sprite",
          element: element.id,
          list_entry: listEntry,
          clip: null,
          file: sprite.file,
          graphic: sprite.graphic,
          src: rect.slice(),
          x: parentOrigin[0] + part.rect[0],
          y: parentOrigin[1] + part.rect[1] + offsetY,
          width: rect[2],
          height: rect[3],
          transparent: sprite.transparent,
          alpha: alphaValue(ctx, resolved),
          sprite_key: part.sprite,
          state: stateName,
          frame: 0,
          slices: null,
        });
      }
      const hit = part.hit || part.rect;
      hits.push({
        element: resolved.id,
        screen: ctx.screen.key,
        rect: [
          parentOrigin[0] + hit[0],
          parentOrigin[1] + hit[1] + offsetY,
          hit[2],
          hit[3],
        ],
        shape: null,
        action: part.action || resolved.action,
        right_action: resolved.right_action,
        double_action: resolved.double_action,
        hint: resolved.hint,
        status_message: resolved.hint != null ? statusMessageText(ctx, resolved.hint) : null,
        tooltip: resolved.tooltip,
        sound: resolved.sound,
        drag: partName === "thumb" ? resolved.drag : null,
        drop: [],
        list_entry: listEntry,
        part: partName,
      });
    };
    drawPart("up", resolved.up, 0, false);
    drawPart("down", resolved.down, 0, false);
    drawPart("thumb", resolved.thumb, thumbOffset, false);
  }

  function drawSlider(element, resolved, ctx, output, hits, parentOrigin, listEntry) {
    const min = resolved.min !== undefined && resolved.min !== null ? (numberRef(ctx, resolved.min) ?? 0) : 0;
    const max = resolved.max !== undefined && resolved.max !== null ? (numberRef(ctx, resolved.max) ?? 0) : DEFAULT_BAR_MAX;
    const value = resolved.value ? (ctx.lookupNumber(resolved.value) ?? min) : min;
    const travel = resolved.travel !== undefined && resolved.travel !== null ? resolved.travel : 0;
    const offset = max > min ? Math.trunc(((value - min) / (max - min)) * travel) : 0;
    if (resolved.knob) {
      const knob = resolved.knob;
      let stateName = null;
      if (isHoveredExact(ctx.state, resolved.id) || ctx.state.pressed === resolved.id) {
        const sprite = ctx.data.sprites[knob.sprite];
        if (sprite && sprite.states && (hasOwn(sprite.states, "hover") || hasOwn(sprite.states, "grabbed"))) {
          if (sprite.states && hasOwn(sprite.states, "grabbed") && ctx.state.pressed === resolved.id) {
            stateName = "grabbed";
          } else stateName = "hover";
        }
      }
      const chosen = chooseSprite(ctx.data, knob.sprite, stateName);
      if (chosen) {
        const { sprite, rect } = chosen;
        output.push({
          kind: "sprite",
          element: element.id,
          list_entry: listEntry,
          clip: null,
          file: sprite.file,
          graphic: sprite.graphic,
          src: rect.slice(),
          x: parentOrigin[0] + knob.rect[0] + offset,
          y: parentOrigin[1] + knob.rect[1],
          width: rect[2],
          height: rect[3],
          transparent: sprite.transparent,
          alpha: alphaValue(ctx, resolved),
          sprite_key: knob.sprite,
          state: stateName,
          frame: 0,
          slices: null,
        });
      }
      const hit = knob.hit || knob.rect;
      hits.push({
        element: resolved.id,
        screen: ctx.screen.key,
        rect: [
          parentOrigin[0] + hit[0] + offset,
          parentOrigin[1] + hit[1],
          hit[2],
          hit[3],
        ],
        shape: null,
        action: resolved.action,
        right_action: resolved.right_action,
        double_action: resolved.double_action,
        hint: resolved.hint,
        status_message: resolved.hint != null ? statusMessageText(ctx, resolved.hint) : null,
        tooltip: resolved.tooltip,
        sound: resolved.sound,
        drag: resolved.drag,
        drop: [],
        list_entry: listEntry,
        part: "knob",
      });
    }
  }

  function clipIntersect(a, b) {
    const x0 = Math.max(a[0], b[0]);
    const y0 = Math.max(a[1], b[1]);
    const x1 = Math.min(a[0] + a[2], b[0] + b[2]);
    const y1 = Math.min(a[1] + a[3], b[1] + b[3]);
    return [x0, y0, Math.max(0, x1 - x0), Math.max(0, y1 - y0)];
  }

  function mergeClip(a, b) {
    if (a === null || a === undefined) return b === undefined ? null : b;
    if (b === null || b === undefined) return a;
    return clipIntersect(a, b);
  }

  function evaluateScreenInner(data, state, screenKey, metrics, output, hits, frontItems, frontHits) {
    const screen = data.screens[screenKey];
    if (!screen) return;
    const rootCtx = makeContext(data, state, screen, null, metrics);
    if (!evalConditions(screen.when, rootCtx)) return;
    let layoutRect = screen.rect;
    for (const layout of screen.layouts || []) {
      if (evalConditions(layout.when, rootCtx)) {
        layoutRect = layout.rect;
        break;
      }
    }
    let screenOrigin = [layoutRect[0], layoutRect[1]];
    const origins = new Map();
    if (screen.follow) {
      const position = followPosition(
        screen.follow,
        screen.rect[2],
        screen.rect[3],
        rootCtx,
        origins,
      );
      if (position) screenOrigin = position;
    }
    const listIds = new Set(
      (screen.elements || []).filter((element) => element.kind === "list").map((element) => element.id),
    );
    const visible = new Map();
    const clips = new Map();
    const frontIds = new Set();
    for (const element of screen.elements || []) {
      if (element.parent && listIds.has(element.parent)) continue;
      if (element.parent && visible.get(element.parent) === false) {
        visible.set(element.id, false);
        continue;
      }
      const parentOrigin = element.parent && origins.has(element.parent)
        ? origins.get(element.parent)
        : screenOrigin;
      const resolved = resolveElement(element, rootCtx);
      if (!resolved) {
        visible.set(element.id, false);
        continue;
      }
      const [sx, sy] = shiftOffset(resolved, rootCtx);
      let absX = parentOrigin[0] + resolved.rect[0] + sx;
      let absY = parentOrigin[1] + resolved.rect[1] + sy;
      if (resolved.follow) {
        const position = followPosition(
          resolved.follow,
          resolved.rect[2],
          resolved.rect[3],
          rootCtx,
          origins,
        );
        if (position) {
          absX = position[0] + sx;
          absY = position[1] + sy;
        }
      }
      const inheritedClip = element.parent ? (clips.get(element.parent) ?? null) : null;
      const ownClip = resolved.clip
        ? [parentOrigin[0] + resolved.clip[0], parentOrigin[1] + resolved.clip[1],
           resolved.clip[2], resolved.clip[3]]
        : null;
      const elementClip = mergeClip(inheritedClip, ownClip);
      const inFront = Boolean(resolved.in_front) ||
        Boolean(element.parent && frontIds.has(element.parent));
      if (inFront) frontIds.add(element.id);
      visible.set(element.id, true);
      origins.set(element.id, [absX, absY]);
      clips.set(element.id, elementClip);
      const outputStart = output.length;
      const hitStart = hits.length;
      if (resolved.kind === "list") {
        const entries = listEntries(resolved, rootCtx);
        const cell = resolved.cell || [resolved.rect[2], resolved.rect[3]];
        if (typeof resolved.sprite === "string" && resolved.sprite !== "") {
          const chosenCell = chooseSprite(data, resolved.sprite, null);
          if (chosenCell) {
            const { sprite, rect } = chosenCell;
            const pushCell = (px, py) => {
              output.push({
                kind: "sprite",
                element: element.id,
                list_entry: null,
                clip: null,
                file: sprite.file,
                graphic: sprite.graphic,
                src: rect.slice(),
                x: px,
                y: py,
                width: rect[2],
                height: rect[3],
                transparent: sprite.transparent,
                alpha: alphaValue(rootCtx, resolved),
                sprite_key: resolved.sprite,
                state: null,
                frame: 0,
                slices: null,
              });
            };
            if (resolved.tile) {
              const columns = Math.max(0, resolved.columns !== undefined && resolved.columns !== null
                ? resolved.columns : 1);
              const rows = Math.max(0, resolved.rows !== undefined && resolved.rows !== null
                ? resolved.rows : 0);
              for (let row = 0; row < rows; row++) {
                for (let column = 0; column < columns; column++) {
                  pushCell(
                    absX + column * cell[0] + Math.floor((cell[0] - rect[2]) / 2),
                    absY + row * cell[1] + Math.floor((cell[1] - rect[3]) / 2),
                  );
                }
              }
            } else {
              pushCell(absX, absY);
            }
          }
        }
        const children = (screen.elements || []).filter((child) => child.parent === element.id);
        for (const entry of entries) {
          const entryX = parentOrigin[0] + resolved.rect[0] + entry.place[0] + sx;
          const entryY = parentOrigin[1] + resolved.rect[1] + entry.place[1] + sy;
          const entryHover = element.id + "#" + entry.index;
          const hovered = isHoveredExact(state, entryHover);
          origins.set(entryHover, [entryX, entryY]);
          const itemMap = rowMap(entry.row, entry.index, hovered);
          const column = cell[0] !== 0 ? Math.trunc(entry.place[0] / cell[0]) : 0;
          const rowIndex = cell[1] !== 0 ? Math.trunc(entry.place[1] / cell[1]) : 0;
          if (!hasOwn(itemMap, "item.row")) itemMap["item.row"] = rowIndex;
          if (!hasOwn(itemMap, "item.column")) itemMap["item.column"] = column;
          const itemCtx = makeContext(data, state, screen, itemMap, metrics);
          let spanCols = 1;
          let spanRows = 1;
          if (resolved.span) {
            const spanValue = (key) => {
              if (key === undefined || key === null) return null;
              let value = hasOwn(itemMap, key) ? itemMap[key] : itemMap[key.replace(/^item\./, "")];
              if (value === undefined) value = itemMap[key.replace(/^item\./, "")];
              return typeof value === "number" ? value : null;
            };
            const columns = spanValue(resolved.span.columns);
            const rows = spanValue(resolved.span.rows);
            if (columns !== null) spanCols = Math.max(1, columns);
            if (rows !== null) spanRows = Math.max(1, rows);
          }
          const entryRect = [
            entryX,
            entryY,
            cell[0] * spanCols,
            cell[1] * spanRows,
          ];
          const listHoverRect = resolved.hover_hit
            ? [
              parentOrigin[0] + resolved.hover_hit[0],
              parentOrigin[1] + resolved.hover_hit[1],
              resolved.hover_hit[2],
              resolved.hover_hit[3],
            ]
            : null;
          pushHitArea(
            hits,
            element,
            resolved,
            itemCtx,
            entryRect,
            null,
            entry.index,
            "entry",
            listHoverRect,
          );
          for (const child of children) {
            const childResolved = resolveElement(child, itemCtx);
            if (!childResolved) continue;
            const [csx, csy] = shiftOffset(childResolved, itemCtx);
            const childX = entryX + childResolved.rect[0] + csx;
            const childY = entryY + childResolved.rect[1] + csy;
            const childClip = childResolved.clip
              ? mergeClip(elementClip, [
                entryX + childResolved.clip[0],
                entryY + childResolved.clip[1],
                childResolved.clip[2],
                childResolved.clip[3],
              ])
              : elementClip;
            const childStart = output.length;
            drawNormalElement(
              child,
              childResolved,
              itemCtx,
              output,
              hits,
              childX,
              childY,
              [entryX, entryY],
              entry.index,
            );
            for (let index = childStart; index < output.length; index++) {
              output[index].clip = mergeClip(output[index].clip, childClip);
            }
          }
        }
      } else if (resolved.kind === "scrollbar") {
        scrollbarDraw(element, resolved, rootCtx, output, hits, parentOrigin, null);
      } else if (resolved.kind === "slider") {
        drawSlider(element, resolved, rootCtx, output, hits, parentOrigin, null);
      } else {
        drawNormalElement(
          element,
          resolved,
          rootCtx,
          output,
          hits,
          absX,
          absY,
          parentOrigin,
          null,
        );
      }
      for (let index = outputStart; index < output.length; index++) {
        output[index].clip = mergeClip(output[index].clip, elementClip);
      }
      if (inFront) {
        if (output.length > outputStart) frontItems.push(...output.splice(outputStart));
        if (hits.length > hitStart) frontHits.push(...hits.splice(hitStart));
      }
    }
  }

  function evaluateWithHits(data, state, metrics) {
    const screens = state.open.slice();
    const order = new Map();
    screens.forEach((key, index) => order.set(key, index));
    screens.sort((left, right) => {
      const leftLayer = data.screens[left] ? data.screens[left].layer : 1e9;
      const rightLayer = data.screens[right] ? data.screens[right].layer : 1e9;
      if (leftLayer !== rightLayer) return leftLayer - rightLayer;
      return order.get(left) - order.get(right);
    });
    const items = [];
    const hits = [];
    const frontItems = [];
    const frontHits = [];
    for (const key of screens) {
      evaluateScreenInner(data, state, key, metrics, items, hits, frontItems, frontHits);
    }
    items.push(...frontItems);
    hits.push(...frontHits);
    return { items, hits };
  }

  function evaluate(data, state, metrics) {
    return evaluateWithHits(data, state, metrics).items;
  }

  function evaluatePreview(data, screenKey, preview, metrics) {
    return evaluate(data, forPreview(data, screenKey, preview), metrics);
  }

  function pointInPolygon(x, y, points) {
    if (!points || points.length < 3) return false;
    let inside = false;
    let j = points.length - 1;
    for (let i = 0; i < points.length; i++) {
      const [xi, yi] = points[i];
      const [xj, yj] = points[j];
      if ((yi > y) !== (yj > y) && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) {
        inside = !inside;
      }
      j = i;
    }
    for (let i = 0; i < points.length; i++) {
      const [x1, y1] = points[i];
      const [x2, y2] = points[j];
      j = i;
      if ((x - x1) * (y2 - y1) === (y - y1) * (x2 - x1) &&
          x >= Math.min(x1, x2) && x <= Math.max(x1, x2) &&
          y >= Math.min(y1, y2) && y <= Math.max(y1, y2)) {
        return true;
      }
    }
    return inside;
  }

  function hitTestAt(data, state, x, y, forHover) {
    const evaluation = evaluateWithHits(data, state);
    for (let index = evaluation.hits.length - 1; index >= 0; index--) {
      const area = evaluation.hits[index];
      const rect = forHover && area.hover_rect ? area.hover_rect : area.rect;
      const inside = area.shape
        ? pointInPolygon(x, y, area.shape)
        : x >= rect[0] && y >= rect[1] &&
          x < rect[0] + rect[2] && y < rect[1] + rect[3];
      if (inside) return area;
    }
    return null;
  }

  function hitTest(data, state, x, y) {
    return hitTestAt(data, state, x, y, false);
  }

  function conditionsHold(data, state, screenKey, conditions, item) {
    const screen = data.screens[screenKey];
    if (!screen) return false;
    const ctx = makeContext(data, state, screen, item);
    return evalConditions(conditions, ctx);
  }

  function ensureScreenDefaults(data, state, key) {
    const screen = data.screens[key];
    if (!screen) return;
    if (screen.pages && screen.pages.length) {
      const pageKey = key + ".page";
      const page = state.values[pageKey];
      if (page === undefined || page === null || page === "") {
        state.values[pageKey] = screen.pages[0];
      }
    }
    const scrollKey = key + ".scroll";
    if (!hasOwn(state.values, scrollKey)) state.values[scrollKey] = 0;
  }

  function applyScreenSample(data, state, screenKey) {
    const screen = data.screens[screenKey];
    if (!screen) return;
    const sample = screen.sample;
    if (sample && sample.values) {
      for (const [key, value] of Object.entries(sample.values)) {
        state.values[key] = copy(value);
      }
    }
    const open = sample && Array.isArray(sample.open) && sample.open.length
      ? sample.open.slice()
      : screenWithBehind(data, screenKey);
    if (!open.includes(screenKey)) open.push(screenKey);
    for (const key of open) ensureScreenDefaults(data, state, key);
    state.open = open;
  }

  function sortedOpenScreensState(state, data) {
    const order = state.open.map((key, index) => ({ key, index }));
    order.sort((left, right) => {
      const leftLayer = data.screens[left.key] ? data.screens[left.key].layer : 1e9;
      const rightLayer = data.screens[right.key] ? data.screens[right.key].layer : 1e9;
      if (leftLayer !== rightLayer) return leftLayer - rightLayer;
      return left.index - right.index;
    });
    return order.map((item) => item.key);
  }

  function topScreenState(state, data, fallback) {
    const screens = sortedOpenScreensState(state, data);
    if (screens.length) return screens[screens.length - 1];
    if (fallback && data.screens[fallback]) return fallback;
    return state.open.length ? state.open[state.open.length - 1] : "";
  }

  function contextForScreen(data, state, screenKey, item) {
    const screen = data.screens[screenKey] ||
      data.screens[topScreenState(state, data, screenKey)] ||
      { key: "", elements: [], pages: [] };
    return makeContext(data, state, screen, item);
  }

  function lookupNumberIn(data, state, screenKey, key) {
    return contextForScreen(data, state, screenKey).lookupNumber(key);
  }

  function lookupValueIn(data, state, screenKey, key) {
    return contextForScreen(data, state, screenKey).lookup(key);
  }

  function normalizeScrollState(data, state, screenKey) {
    const screen = data.screens[screenKey];
    if (!screen) return;
    const scrollbar = (screen.elements || []).find((element) => element.kind === "scrollbar");
    if (!scrollbar) return;
    const list = (screen.elements || []).find((element) => element.id === scrollbar.target);
    if (!list) return;
    const source = list.source ? lookupValueIn(data, state, screenKey, list.source) : null;
    const rows = Array.isArray(source) ? source.length : 0;
    const visible = Math.max(0, list.rows !== undefined && list.rows !== null ? list.rows : rows);
    const maxTop = Math.max(0, rows - visible);
    const key = screenKey + ".scroll";
    const current = lookupNumberIn(data, state, screenKey, key);
    const clamped = Math.max(0, Math.min(maxTop, current === null ? 0 : current));
    state.values[key] = clamped;
  }

  function syncScrollbarOffsetsState(data, state, screenKey) {
    const screen = data.screens[screenKey];
    if (!screen) return;
    for (const element of screen.elements || []) {
      if (element.kind !== "scrollbar") continue;
      if (!element.position || typeof element.position !== "object" ||
          !hasOwn(element.position, "value")) continue;
      const target = (screen.elements || []).find((item) => item.id === element.target);
      const source = target && target.source ? lookupValueIn(data, state, screenKey, target.source) : null;
      const rows = Array.isArray(source) ? source.length : 0;
      const visible = target
        ? Math.max(0, target.rows !== undefined && target.rows !== null ? target.rows : rows)
        : 0;
      const travel = element.travel !== undefined && element.travel !== null ? element.travel : 0;
      const top = lookupNumberIn(data, state, screenKey, screenKey + ".scroll") ?? 0;
      state.values[element.position.value] = scrollbarThumbOffset(travel, rows, visible, top);
    }
  }

  function afterStateChangeState(data, state) {
    for (const key of state.open.slice()) {
      normalizeScrollState(data, state, key);
      syncScrollbarOffsetsState(data, state, key);
    }
  }

  function openScreenState(data, state, key, page) {
    const screen = data.screens[key];
    if (!screen) return;
    for (const closeKey of screen.closes || []) {
      const index = state.open.indexOf(closeKey);
      if (index >= 0) state.open.splice(index, 1);
    }
    if (!state.open.includes(key)) {
      state.open.push(key);
      ensureScreenDefaults(data, state, key);
    }
    if (page) state.values[key + ".page"] = page;
  }

  function closeScreenState(state, key) {
    const index = state.open.indexOf(key);
    if (index >= 0) state.open.splice(index, 1);
  }

  function selectEntryState(data, state, listName, entry) {
    let source = null;
    for (const key of state.open) {
      const screen = data.screens[key];
      if (!screen) continue;
      const list = (screen.elements || []).find((element) =>
        element.kind === "list" &&
        (element.id === listName || element.source === listName));
      if (list && list.source) {
        source = list.source;
        break;
      }
    }
    if (!source) source = listName;
    const rows = state.values[source];
    if (!Array.isArray(rows)) return;
    rows.forEach((row, index) => {
      if (row && typeof row === "object") row["item.selected"] = index === entry;
    });
  }

  function effectMessageTextIn(data, state, screenKey, key) {
    const def = data.messages.messages[key];
    const ctx = contextForScreen(data, state, screenKey);
    if (!def) return ctx.render(key);
    const text = ctx.render(def.text);
    if (def.category && data.messages.categories[def.category]) {
      const category = data.messages.categories[def.category];
      return "[ " + ctx.render(category.label) + " ] " + text;
    }
    return text;
  }

  function wheelState(data, state, x, y, delta, activeTooltip) {
    if (!delta) return false;
    const candidates = [];
    if (activeTooltip && data.screens[activeTooltip]) candidates.push(activeTooltip);
    candidates.push(...sortedOpenScreensState(state, data).reverse());
    for (const key of candidates) {
      const screen = data.screens[key];
      if (!screen) continue;
      if (!screen.wheel && activeTooltip !== key) continue;
      if (!conditionsHold(data, state, key, screen.when || [], null)) continue;
      let origin = [screen.rect[0], screen.rect[1]];
      for (const layout of screen.layouts || []) {
        if (conditionsHold(data, state, key, layout.when || [], null)) {
          origin = [layout.rect[0], layout.rect[1]];
          break;
        }
      }
      const width = Math.max(1, screen.rect[2]);
      const height = Math.max(1, screen.rect[3]);
      if (!(x >= origin[0] && y >= origin[1] &&
            x < origin[0] + width && y < origin[1] + height)) continue;
      const scrollbar = (screen.elements || []).find((element) => element.kind === "scrollbar");
      const list = (scrollbar && (screen.elements || []).find((element) => element.id === scrollbar.target)) ||
        (screen.elements || []).find((element) => element.kind === "list");
      if (!list) continue;
      const source = list.source ? lookupValueIn(data, state, key, list.source) : null;
      const rows = Array.isArray(source) ? source.length : 0;
      const visible = Math.max(0, list.rows !== undefined && list.rows !== null ? list.rows : rows);
      const maxTop = Math.max(0, rows - visible);
      const scrollKey = key + ".scroll";
      const current = lookupNumberIn(data, state, key, scrollKey) ?? 0;
      state.values[scrollKey] = Math.max(0, Math.min(maxTop, current + (delta > 0 ? 1 : -1)));
      syncScrollbarOffsetsState(data, state, key);
      return true;
    }
    return false;
  }

  function elementSuffix(element) {
    if (typeof element !== "string") return null;
    const dash = element.lastIndexOf("-");
    if (dash < 0) return null;
    return parseInteger(element.slice(dash + 1));
  }

  function charAllowed(ch, filter) {
    const alphanumeric = /^[A-Za-z0-9]$/.test(ch);
    const passwordSymbol = "#$%&!_+-*^@".includes(ch);
    switch (filter) {
      case "letters":
      case "name":
        return /^[A-Za-z]$/.test(ch);
      case "digits":
        return /^[0-9]$/.test(ch);
      case "letters-digits":
        return alphanumeric;
      case "password":
        return alphanumeric || passwordSymbol;
      case "email":
        return alphanumeric || passwordSymbol || ch === ".";
      case "amount":
        return /^[0-9]$/.test(ch);
      default:
        return ch.charCodeAt(0) >= 32 && ch.charCodeAt(0) !== 0x7f;
    }
  }

  function applyTextCase(text, letterCase) {
    switch (letterCase || "as-typed") {
      case "upper":
        return text.toUpperCase();
      case "lower":
        return text.toLowerCase();
      case "first-upper": {
        const chars = Array.from(text);
        if (!chars.length) return "";
        const first = chars[0].toUpperCase();
        return first + chars.slice(1).join("");
      }
      case "name": {
        const chars = Array.from(text);
        if (!chars.length) return "";
        chars[0] = chars[0].toUpperCase();
        let letterCount = 0;
        let afterSpace = false;
        for (let index = 0; index < chars.length; index++) {
          const ch = chars[index];
          if (ch >= "A" && ch <= "Z") {
            if (letterCount > 1 || afterSpace) {
              chars[index] = ch.toLowerCase();
              afterSpace = false;
            } else {
              letterCount += 1;
              afterSpace = true;
            }
          } else {
            afterSpace = false;
          }
        }
        return chars.join("");
      }
      default:
        return text;
    }
  }

  function createGame(data) {
    const initial = {};
    for (const [key, screen] of Object.entries(data.screens || {})) {
      initial[key] = {
        rect: screen.rect.slice(),
        layouts: copy(screen.layouts || []),
      };
    }
    const game = {
      data,
      state: createState(data),
      viewKey: initialScreen(data),
      statusText: "",
      lastActionKey: null,
      activeTooltip: null,
      pointer: null,
      password: "",
      measureText: null,
    };

    function resetWindows() {
      for (const [key, screen] of Object.entries(data.screens || {})) {
        const saved = initial[key];
        if (!saved) continue;
        screen.rect = saved.rect.slice();
        screen.layouts = copy(saved.layouts);
      }
    }

    function openScreen(key, page) {
      const screen = data.screens[key];
      if (!screen) return;
      openScreenState(data, game.state, key, page);
      if (game.activeTooltip && !game.state.open.includes(game.activeTooltip)) {
        game.activeTooltip = null;
      }
    }

    function closeScreen(key) {
      closeScreenState(game.state, key);
      if (game.activeTooltip === key) game.activeTooltip = null;
    }

    function fireAction(area) {
      if (!area) return;
      const actionKey = area.action;
      if (!actionKey) return;
      game.lastActionKey = actionKey;
      const sourceScreen = area.screen || topScreenState(game.state, data, game.viewKey);
      const action = data.actions[actionKey];
      if (!action) return;
      const effects = (action.effects || []).filter((effect) =>
        conditionsHold(data, game.state, sourceScreen, effect.when || [], null));
      const ctx = contextForScreen(data, game.state, sourceScreen);
      for (const effect of effects) {
        switch (effect.effect) {
          case "open":
            openScreen(effect.screen, effect.page);
            break;
          case "close":
            closeScreen(effect.screen || sourceScreen);
            break;
          case "page":
            game.state.values[effect.screen + ".page"] = effect.page;
            break;
          case "set": {
            let next;
            if (effect.value_from !== undefined && effect.value_from !== null) {
              const source = effect.value_from;
              let looked;
              if (source === "item.index") {
                looked = area.list_entry !== null && area.list_entry !== undefined
                  ? area.list_entry
                  : undefined;
              } else if (source === "element.index" || source === "element.suffix") {
                const suffix = elementSuffix(area.element);
                looked = suffix === null ? undefined : suffix;
              } else {
                const key = source.startsWith("value:") ? source.slice(6) : source;
                looked = ctx.lookup(key);
              }
              if (looked !== undefined && looked !== null) {
                const value = copy(looked);
                if (typeof value === "number") {
                  const base = effect.base
                    ? (ctx.lookupNumber(effect.base) ?? 0)
                    : 0;
                  looked = value * (effect.multiply ?? 1) + (effect.add ?? 0) +
                    base * (effect.base_multiply ?? 0);
                } else {
                  looked = value;
                }
                next = looked;
              }
            } else if (effect.literal !== undefined && effect.literal !== null) {
              next = copy(effect.literal);
            }
            if (typeof next === "number" && effect.max_from) {
              const max = ctx.lookupNumber(effect.max_from);
              if (max !== null && next > max) next = undefined;
            }
            if (next !== undefined) game.state.values[effect.value] = next;
            break;
          }
          case "toggle": {
            const current = ctx.lookup(effect.value);
            if (typeof current === "boolean") game.state.values[effect.value] = !current;
            else if (typeof current === "number") game.state.values[effect.value] = current === 0 ? 1 : 0;
            else game.state.values[effect.value] = true;
            break;
          }
          case "step": {
            const min = effect.min === undefined ? null : effect.min;
            const max = effect.max === undefined ? null : effect.max;
            const currentRaw = ctx.lookupNumber(effect.value);
            const current = currentRaw === null ? (min === null ? 0 : min) : currentRaw;
            let next = current + effect.by;
            if (effect.wrap && min !== null && max !== null && max >= min) {
              const range = max - min + 1;
              next = min + ((((next - min) % range) + range) % range);
            } else {
              if (min !== null) next = Math.max(min, next);
              if (max !== null) next = Math.min(max, next);
            }
            game.state.values[effect.value] = next;
            break;
          }
          case "focus":
            game.state.focused = effect.element === undefined ? null : effect.element;
            break;
          case "message":
            game.statusText = effectMessageTextIn(data, game.state, sourceScreen, effect.message);
            break;
          case "sound":
            break;
          case "select":
            if (area.list_entry !== null && area.list_entry !== undefined) {
              selectEntryState(data, game.state, effect.list, area.list_entry);
            }
            break;
          case "keypad": {
            const maxLength = Math.max(0,
              effect.max_length === undefined || effect.max_length === null
                ? 16
                : effect.max_length);
            const passwordLength = () => Array.from(game.password).length;
            if (effect.operation === "select") {
              const col = effect.column
                ? Math.max(0, Math.min(5, ctx.lookupNumber(effect.column) ?? 0))
                : 0;
              const row = effect.row
                ? Math.max(0, Math.min(5, ctx.lookupNumber(effect.row) ?? 0))
                : 0;
              const keys = "abcdefghijklmnopqrstuvwxyz0123456789";
              const ch = keys[row * 6 + col];
              if (ch && passwordLength() < maxLength) game.password += ch;
            } else if (effect.operation === "space") {
              if (passwordLength() < maxLength) game.password += " ";
            } else if (effect.operation === "delete") {
              const chars = Array.from(game.password);
              chars.pop();
              game.password = chars.join("");
            }
            game.state.values[effect.value] = "*".repeat(passwordLength());
            break;
          }
          case "type": {
            let found = null;
            for (const screenKey of sortedOpenScreensState(game.state, data).reverse()) {
              const screen = data.screens[screenKey];
              if (!screen) continue;
              const element = (screen.elements || []).find((candidate) =>
                candidate.id === effect.element && candidate.kind === "edit");
              if (!element) continue;
              const editCtx = makeContext(data, game.state, screen, null);
              const resolved = resolveElement(element, editCtx);
              if (resolved) {
                found = { element: resolved, ctx: editCtx };
                break;
              }
            }
            if (found) {
              const element = found.element;
              if (element.editable !== false) {
                const key = element.value || "";
                const currentRaw = found.ctx.lookup(key);
                const current = typeof currentRaw === "string" ? currentRaw :
                  (typeof currentRaw === "number" ? String(currentRaw) :
                    (typeof currentRaw === "boolean" ? String(currentRaw) : ""));
                let next = current;
                const filter = element.filter || "any";
                const spaces = element.spaces || "any";
                const maxLength = Math.max(0,
                  element.max_length === undefined || element.max_length === null
                    ? 64
                    : element.max_length);
                let maxAmount = null;
                if (element.max !== undefined && element.max !== null) {
                  maxAmount = numberRef(found.ctx, element.max);
                }
                for (const ch of Array.from(effect.text || "")) {
                  if (ch === "\n" || ch === "\r") {
                    if (element.multiline && Array.from(next).length < maxLength) next += "\n";
                    continue;
                  }
                  if (Array.from(next).length >= maxLength) break;
                  if (ch === " ") {
                    if (spaces === "none") continue;
                    if (spaces === "single" && (next === "" || next.endsWith(" "))) continue;
                  } else if (!charAllowed(ch, filter)) {
                    continue;
                  }
                  next += ch;
                  if ((filter === "amount" || filter === "digits") && maxAmount !== null) {
                    const number = parseInteger(next.trim());
                    if (number !== null && number > maxAmount) next = String(maxAmount);
                  }
                }
                if (next !== current) {
                  next = applyTextCase(next, element.letter_case);
                  game.state.values[key] = next;
                }
              }
            }
            break;
          }
          default:
            break;
        }
      }
      afterStateChangeState(data, game.state);
      if (game.state.open.length && !game.state.open.includes(game.viewKey)) {
        game.viewKey = topScreenState(game.state, data, game.viewKey);
      }
    }

    game.resetWindows = resetWindows;
    game.startGame = function (openKey) {
      resetWindows();
      game.state = createState(data);
      const key = openKey && data.screens[openKey] ? openKey : game.viewKey;
      game.viewKey = key;
      applyScreenSample(data, game.state, key);
      game.activeTooltip = null;
      game.statusText = "";
      game.lastActionKey = null;
      game.pointer = null;
      game.password = "";
      return game.state;
    };
    game.jumpToScreen = game.startGame;
    game.openScreen = function (key, page) {
      openScreen(key, page);
      afterStateChangeState(data, game.state);
    };
    game.closeScreen = function (key) {
      closeScreen(key);
      afterStateChangeState(data, game.state);
    };
    game.activateAction = function (actionKey, sourceScreen, extra) {
      fireAction({
        action: actionKey,
        screen: sourceScreen || topScreenState(game.state, data, game.viewKey),
        ...(extra || {}),
      });
    };
    game.fireAction = fireAction;
    game.clickArea = function (area) {
      if (!area) return false;
      if (area.action) {
        fireAction(area);
        return true;
      }
      if (game.state.focused !== area.element) {
        game.state.focused = area.element;
        return true;
      }
      return false;
    };
    game.evaluateWithHits = function () {
      let pushed = null;
      if (game.activeTooltip && !game.state.open.includes(game.activeTooltip) &&
          data.screens[game.activeTooltip]) {
        game.state.open.push(game.activeTooltip);
        pushed = game.activeTooltip;
      }
      const result = evaluateWithHits(data, game.state, game.measureText || null);
      if (pushed) {
        const index = game.state.open.lastIndexOf(pushed);
        if (index >= 0) game.state.open.splice(index, 1);
      }
      return result;
    };
    game.evaluate = function () {
      return game.evaluateWithHits().items;
    };
    game.hitTestAt = function (x, y, forHover) {
      return hitTestAt(data, game.state, x, y, forHover);
    };
    game.clickAt = function (x, y) {
      const area = hitTestAt(data, game.state, x, y, false);
      if (!area) return null;
      game.clickArea(area);
      return area;
    };
    game.wheelAt = function (x, y, delta) {
      game.state.pointer = [x, y];
      return wheelState(data, game.state, x, y, delta, game.activeTooltip);
    };
    game.topScreen = function () {
      return topScreenState(game.state, data, game.viewKey);
    };
    game.sortedOpenScreens = function () {
      return sortedOpenScreensState(game.state, data);
    };
    game.afterStateChange = function () {
      afterStateChangeState(data, game.state);
    };
    game.normalizeScroll = function (key) {
      normalizeScrollState(data, game.state, key);
    };
    game.syncScrollbarOffsets = function (key) {
      syncScrollbarOffsetsState(data, game.state, key);
    };
    return game;
  }

  const api = {
    createState,
    createGame,
    forPreview,
    parseTemplate,
    renderTemplate,
    resolveColor,
    rgbFromHex,
    hexFromRgb,
    evaluate,
    evaluatePreview,
    fitZoom,
    evaluateWithHits,
    hitTest,
    hitTestAt,
    conditionsHold,
    mergeClip,
    statusMessageText,
    makeContext,
  };

  if (typeof module !== "undefined" && module.exports) {
    module.exports = api;
  }
  root.GuiViewer = api;

  // Browser UI. Only runs when a document exists.
  if (typeof document === "undefined" || typeof window === "undefined") return;
  const baseData = root.GUI_EXPORT;
  if (!baseData) return;

  function start() {
    const data = JSON.parse(JSON.stringify(baseData));
    const screenList = document.getElementById("screen-list");
    const previewSelect = document.getElementById("preview-select");
    const zoomSelect = document.getElementById("zoom-select");
    const resetButton = document.getElementById("reset-button");
    const infoLine = document.getElementById("info-line");
    const canvas = document.getElementById("screen-canvas");
    const ctx = canvas.getContext("2d");
    const stage = canvas.parentElement;
    const mainArea = stage.parentElement;
    const imageCache = new Map();
    const game = createGame(data);
    game.measureText = (text, face, size, bold) => {
      ctx.save();
      ctx.font = (bold ? "bold " : "") + size + "px \"" + face + "\", sans-serif";
      const width = ctx.measureText(String(text)).width;
      ctx.restore();
      return width;
    };
    let lastViewKey = game.viewKey;
    let pendingClick = null;
    let windowDrag = null;
    let thumbDrag = null;
    let sliderDrag = null;
    let dragMoved = false;
    let pointerDown = false;

    function screenLabel(key) {
      const screen = data.screens[key];
      if (screen && screen.name) return screen.name;
      return key.split("-").map((part) =>
        part ? part[0].toUpperCase() + part.slice(1) : part).join(" ");
    }

    function clone(value) {
      return JSON.parse(JSON.stringify(value));
    }

    function imageFor(path) {
      if (!path) return null;
      let entry = imageCache.get(path);
      if (!entry) {
        const image = new Image();
        entry = { image, loaded: false, failed: false };
        image.onload = () => {
          entry.loaded = true;
          draw();
        };
        image.onerror = () => {
          entry.failed = true;
        };
        image.src = "../" + path;
        imageCache.set(path, entry);
      }
      return entry.loaded ? entry.image : null;
    }

    function collectImagePaths() {
      const paths = new Set();
      for (const sprite of Object.values(data.sprites || {})) {
        for (const cut of Object.values(sprite.cuts || {})) {
          if (cut && cut.image) paths.add(cut.image);
        }
      }
      for (const picture of Object.values(data.pictures || {})) {
        if (picture && picture.image) paths.add(picture.image);
      }
      return Array.from(paths).sort();
    }

    function preloadImages(done) {
      const paths = collectImagePaths();
      if (!paths.length) {
        done();
        return;
      }
      let remaining = paths.length;
      infoLine.textContent = "Loading pictures…";
      for (const path of paths) {
        const image = new Image();
        const entry = { image, loaded: false, failed: false };
        imageCache.set(path, entry);
        const finish = (loaded) => {
          entry.loaded = loaded;
          entry.failed = !loaded;
          remaining--;
          if (remaining === 0) done();
        };
        image.onload = () => finish(true);
        image.onerror = () => finish(false);
        image.src = "../" + path;
      }
    }

    function contextFor(key, item) {
      return contextForScreen(data, game.state, key, item);
    }

    function lookupNumber(key) {
      return contextFor(game.topScreen()).lookupNumber(key);
    }

    function lookupValue(key) {
      return contextFor(game.topScreen()).lookup(key);
    }

    function drawSpriteOp(op) {
      const sprite = data.sprites[op.sprite_key];
      if (!sprite) {
        ctx.save();
        ctx.strokeStyle = "#606060";
        ctx.strokeRect(op.x + 0.5, op.y + 0.5, op.width - 1, op.height - 1);
        ctx.restore();
        return;
      }
      const stateName = op.state && sprite.cuts[op.state] ? op.state : "normal";
      const cut = sprite.cuts[stateName] || sprite.cuts.normal;
      if (!cut || !cut.image) {
        ctx.fillStyle = "rgba(80,80,80,0.35)";
        ctx.fillRect(op.x, op.y, op.width, op.height);
        return;
      }
      const image = imageFor(cut.image);
      if (!image) return;
      const frame = op.frame || 0;
      const imageX = (sourceX) => cut.rect[0] + frame * cut.frame_step[0] +
        (sourceX - (cut.source_rect[0] + frame * cut.source_frame_step[0]));
      const imageY = (sourceY) => cut.rect[1] + frame * cut.frame_step[1] +
        (sourceY - (cut.source_rect[1] + frame * cut.source_frame_step[1]));
      ctx.save();
      ctx.globalAlpha = (op.alpha === undefined ? 255 : op.alpha) / 255;
      if (Array.isArray(op.slices)) {
        const [sx, sy, sw, sh] = op.src;
        const dw = op.width > 0 ? op.width : sw;
        const dh = op.height > 0 ? op.height : sh;
        if (sw > 0 && sh > 0 && dw > 0 && dh > 0) {
          const left = Math.min(Math.max(0, Math.trunc(op.slices[0])), sw, dw);
          const right = Math.min(Math.max(0, Math.trunc(op.slices[2])), sw - left, dw - left);
          const top = Math.min(Math.max(0, Math.trunc(op.slices[1])), sh, dh);
          const bottom = Math.min(Math.max(0, Math.trunc(op.slices[3])), sh - top, dh - top);
          const middleW = sw - left - right;
          const middleH = sh - top - bottom;
          const destMiddleW = dw - left - right;
          const destMiddleH = dh - top - bottom;
          const x = op.x;
          const y = op.y;
          const drawPart = (src, dx, dy, w, h) => {
            if (src[2] <= 0 || src[3] <= 0 || w <= 0 || h <= 0) return;
            ctx.drawImage(image, imageX(src[0]), imageY(src[1]), src[2], src[3],
              dx, dy, w, h);
          };
          if (left > 0 && top > 0) drawPart([sx, sy, left, top], x, y, left, top);
          if (right > 0 && top > 0) {
            drawPart([sx + sw - right, sy, right, top], x + dw - right, y, right, top);
          }
          if (left > 0 && bottom > 0) {
            drawPart([sx, sy + sh - bottom, left, bottom], x, y + dh - bottom, left, bottom);
          }
          if (right > 0 && bottom > 0) {
            drawPart([sx + sw - right, sy + sh - bottom, right, bottom],
              x + dw - right, y + dh - bottom, right, bottom);
          }
          if (top > 0 && middleW > 0 && destMiddleW > 0) {
            let dx = left;
            while (dx < left + destMiddleW) {
              const w = Math.min(middleW, left + destMiddleW - dx);
              drawPart([sx + left, sy, w, top], x + dx, y, w, top);
              dx += w;
            }
          }
          if (bottom > 0 && middleW > 0 && destMiddleW > 0) {
            let dx = left;
            while (dx < left + destMiddleW) {
              const w = Math.min(middleW, left + destMiddleW - dx);
              drawPart([sx + left, sy + sh - bottom, w, bottom],
                x + dx, y + dh - bottom, w, bottom);
              dx += w;
            }
          }
          if (left > 0 && middleH > 0 && destMiddleH > 0) {
            let dy = top;
            while (dy < top + destMiddleH) {
              const h = Math.min(middleH, top + destMiddleH - dy);
              drawPart([sx, sy + top, left, h], x, y + dy, left, h);
              dy += h;
            }
          }
          if (right > 0 && middleH > 0 && destMiddleH > 0) {
            let dy = top;
            while (dy < top + destMiddleH) {
              const h = Math.min(middleH, top + destMiddleH - dy);
              drawPart([sx + sw - right, sy + top, right, h],
                x + dw - right, y + dy, right, h);
              dy += h;
            }
          }
          if (middleW > 0 && middleH > 0 && destMiddleW > 0 && destMiddleH > 0) {
            let dy = top;
            while (dy < top + destMiddleH) {
              const h = Math.min(middleH, top + destMiddleH - dy);
              let dx = left;
              while (dx < left + destMiddleW) {
                const w = Math.min(middleW, left + destMiddleW - dx);
                drawPart([sx + left, sy + top, w, h], x + dx, y + dy, w, h);
                dx += w;
              }
              dy += h;
            }
          }
        }
      } else {
        ctx.drawImage(image, imageX(op.src[0]), imageY(op.src[1]), op.src[2], op.src[3],
          op.x, op.y, op.width, op.height);
      }
      ctx.restore();
    }

    function drawWithClip(item, paint) {
      ctx.save();
      if (item.clip) {
        ctx.beginPath();
        ctx.rect(item.clip[0], item.clip[1], item.clip[2], item.clip[3]);
        ctx.clip();
      }
      paint();
      ctx.restore();
    }

    function graphicNumber(value) {
      if (typeof value === "number") return Math.trunc(value);
      if (typeof value === "string") {
        const parsed = parseInteger(value);
        return parsed === null ? null : parsed;
      }
      if (typeof value === "boolean") return value ? 1 : 0;
      return null;
    }

    function findPictureGraphic(rule, value) {
      const number = graphicNumber(value);
      if (number === null || number <= 0 || !rule || rule.graphic === 0) return null;
      const resource = number * rule.multiply + rule.add;
      for (const meta of Object.values(data.pictures || {})) {
        if (meta && meta.file === rule.graphic && meta.resource === resource) return meta;
      }
      return null;
    }

    function figureKeyFor(item) {
      for (const key of game.state.open) {
        const screen = data.screens[key];
        if (!screen) continue;
        const element = (screen.elements || []).find((candidate) =>
          candidate.id === item.element && candidate.kind === "figure");
        if (element && element.value) return element.value;
      }
      for (const screen of Object.values(data.screens)) {
        const element = (screen.elements || []).find((candidate) =>
          candidate.id === item.element && candidate.kind === "figure");
        if (element && element.value) return element.value;
      }
      return null;
    }

    function drawGraphicPlaceholder(item) {
      ctx.save();
      ctx.globalAlpha = (item.alpha === undefined ? 255 : item.alpha) / 255;
      ctx.strokeStyle = "#a0a0a0";
      ctx.strokeRect(item.rect[0] + 0.5, item.rect[1] + 0.5,
        item.rect[2] - 1, item.rect[3] - 1);
      ctx.fillStyle = "#dcdcdc";
      const fallback = defaultStyle({ data });
      ctx.font = ((fallback.bold ? "bold " : "") + fallback.size) +
        "px \"" + fallback.face + "\", sans-serif";
      ctx.textBaseline = "top";
      const label = typeof item.value === "string" || typeof item.value === "number"
        ? String(item.value) : "";
      if (label) ctx.fillText(label, item.rect[0] + 2, item.rect[1] + 2);
      ctx.restore();
    }

    function drawGraphic(item) {
      const rule = item.picture || defaultPictureKind();
      const meta = findPictureGraphic(rule, item.value);
      if (!meta || !meta.image) {
        drawGraphicPlaceholder(item);
        return;
      }
      const image = imageFor(meta.image);
      if (!image) return;
      const base = Array.isArray(rule.crop) && rule.crop.length === 4
        ? rule.crop
        : [0, 0, image.width, image.height];
      const step = rule.frame_width !== null && rule.frame_width !== undefined
        ? rule.frame_width
        : base[2];
      const frame = item.frame || 0;
      const src = [base[0] + frame * step, base[1], base[2], base[3]];
      let drawSrc = src.slice();
      let drawW = src[2];
      let drawH = src[3];
      let dstX;
      let dstY;
      if (rule.anchor) {
        const [anchorX, anchorY] = rule.anchor;
        if (rule.fit) {
          const maxW = rule.fit[0];
          const maxH = rule.fit[1];
          const frameW = src[2];
          const frameH = src[3];
          dstX = item.rect[0] + anchorX - Math.trunc(frameW / 2);
          dstY = item.rect[1] + Math.max(anchorY - Math.trunc(frameH / 2), 0);
          if (frameH > maxH) {
            const excess = frameH - maxH;
            const steps = rule.trim_every > 0
              ? Math.min(Math.trunc((excess - 1) / rule.trim_every), rule.trim_steps)
              : 0;
            drawSrc[1] += steps * rule.trim_step;
            drawH = maxH;
          }
          if (frameW > maxW) {
            const trim = Math.trunc((frameW - maxW) / 2);
            drawSrc[0] += trim;
            drawW = maxW;
            dstX = item.rect[0];
          }
        } else {
          dstX = item.rect[0] + anchorX - Math.trunc(src[2] / 2);
          dstY = item.rect[1] + anchorY - Math.trunc(src[3] / 2);
        }
        if (rule.view) {
          const clipLeft = item.rect[0];
          const clipTop = item.rect[1];
          const clipRight = clipLeft + rule.view[0];
          const clipBottom = clipTop + rule.view[1];
          const cutLeft = Math.max(0, clipLeft - dstX);
          const cutTop = Math.max(0, clipTop - dstY);
          const overRight = Math.max(0, dstX + drawW - clipRight);
          const overBottom = Math.max(0, dstY + drawH - clipBottom);
          if (cutLeft > 0) {
            drawSrc[0] += cutLeft;
            drawW -= cutLeft;
            dstX = clipLeft;
          }
          if (cutTop > 0) {
            drawSrc[1] += cutTop;
            drawH -= cutTop;
            dstY = clipTop;
          }
          drawW -= overRight;
          drawH -= overBottom;
        }
      } else if (item.align === "center") {
        dstX = item.rect[0] + Math.trunc(item.rect[2] / 2) - Math.trunc(src[2] / 2);
        dstY = item.rect[1] + Math.trunc(item.rect[3] / 2) - Math.trunc(src[3] / 2);
      } else {
        dstX = item.rect[0];
        dstY = item.rect[1];
      }
      if (drawW <= 0 || drawH <= 0) return;
      ctx.save();
      ctx.globalAlpha = (item.alpha === undefined ? 255 : item.alpha) / 255;
      ctx.drawImage(image, drawSrc[0], drawSrc[1], drawW, drawH,
        dstX, dstY, drawW, drawH);
      ctx.restore();
    }

    function drawFigure(item) {
      const valueKey = figureKeyFor(item);
      let meta = null;
      for (const candidate of Object.values(data.pictures || {})) {
        if (candidate && candidate.kind === "figure" && candidate.value === valueKey) {
          meta = candidate;
          break;
        }
      }
      if (!meta && valueKey && data.pictures) meta = data.pictures["figure-" + valueKey];
      if (meta && meta.image) {
        const image = imageFor(meta.image);
        if (image) {
          const rect = meta.rect || [0, 0, image.width, image.height];
          const width = rect[2] || image.width;
          const height = rect[3] || image.height;
          const px = item.rect[0] + Math.trunc((item.rect[2] - width) / 2);
          const py = item.rect[1] + Math.trunc((item.rect[3] - height) / 2);
          ctx.save();
          ctx.globalAlpha = 1;
          ctx.drawImage(image, rect[0], rect[1], width, height, px, py, width, height);
          ctx.restore();
          return;
        }
      }
      ctx.save();
      ctx.strokeStyle = "#c8c878";
      ctx.strokeRect(item.rect[0] + 0.5, item.rect[1] + 0.5,
        item.rect[2] - 1, item.rect[3] - 1);
      ctx.fillStyle = "#dcdcdc";
      const fallback = defaultStyle({ data });
      ctx.font = ((fallback.bold ? "bold " : "") + fallback.size) +
        "px \"" + fallback.face + "\", sans-serif";
      ctx.textBaseline = "top";
      ctx.fillText("figure", item.rect[0] + 2, item.rect[1] + 2);
      ctx.restore();
    }

    function draw() {
      const evaluation = game.evaluateWithHits();
      const items = evaluation.items;
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      ctx.globalAlpha = 1;
      ctx.fillStyle = "#080808";
      ctx.fillRect(0, 0, canvas.width, canvas.height);
      for (const item of items) {
        drawWithClip(item, () => {
          if (item.kind === "sprite") {
            drawSpriteOp(item);
          } else if (item.kind === "fill") {
            ctx.save();
            ctx.globalAlpha = item.alpha / 255;
            ctx.fillStyle = item.color;
            ctx.fillRect(item.rect[0], item.rect[1], item.rect[2], item.rect[3]);
            ctx.restore();
          } else if (item.kind === "text") {
            ctx.save();
            ctx.globalAlpha = (item.alpha === undefined ? 255 : item.alpha) / 255;
            ctx.font = (item.bold ? "bold " : "") + item.size + "px \"" + item.face + "\", sans-serif";
            ctx.fillStyle = item.color;
            ctx.textBaseline = "top";
            ctx.textAlign = item.align === "center" ? "center" :
              item.align === "right" ? "right" : "left";
            ctx.fillText(item.text, item.x, item.y);
            if (item.underline) {
              const width = ctx.measureText(item.text).width;
              const left = item.align === "center" ? item.x - width / 2 :
                item.align === "right" ? item.x - width : item.x;
              ctx.fillRect(left, item.y + item.size + 1, width, 1);
            }
            ctx.restore();
          } else if (item.kind === "graphic") {
            drawGraphic(item);
          } else if (item.kind === "figure") {
            drawFigure(item);
          } else if (item.kind === "special") {
            const fill = item.settings && typeof item.settings.fill === "string"
              ? item.settings.fill : null;
            if (fill) {
              ctx.save();
              ctx.fillStyle = resolveColor(data, fill);
              ctx.fillRect(item.rect[0], item.rect[1], item.rect[2], item.rect[3]);
              ctx.restore();
            }
          }
        });
      }
      // Status line message at the client's place, using the bottom-bar style.
      if (game.statusText) {
        const style = data.theme.styles["bottom-bar"] || data.theme.default_style;
        ctx.save();
        ctx.font = ((style && style.bold) ? "bold " : "") +
          (style ? style.size : 0) + "px \"" +
          (style ? style.face : "") + "\", sans-serif";
        ctx.fillStyle = style ? resolveColor(data, style.color) : "#000000";
        ctx.textBaseline = "top";
        ctx.fillText(game.statusText, 99, 455);
        ctx.restore();
      }
      updateInfoLine();
    }

    function updateInfoLine() {
      const parts = [];
      if (game.statusText) parts.push("Status: " + game.statusText);
      if (game.lastActionKey) {
        const action = data.actions[game.lastActionKey];
        if (action) {
          parts.push("Last action: " + action.name +
            (action.description ? " — " + action.description : ""));
        } else {
          parts.push("Last action: " + game.lastActionKey);
        }
      }
      if (!parts.length) {
        parts.push("Hover a part for its status or click a control to use the interface.");
      }
      infoLine.textContent = parts.join("  •  ");
      infoLine.title = infoLine.textContent;
    }

    function hoverId(area) {
      if (!area) return null;
      if (area.part && area.part !== "knob") return area.element + "#" + area.part;
      if (area.list_entry !== null && area.list_entry !== undefined &&
          area.part === "entry") {
        return area.element + "#" + area.list_entry;
      }
      return area.element;
    }

    function updateHover(x, y) {
      if (windowDrag || thumbDrag || sliderDrag) return null;
      game.state.pointer = [x, y];
      game.pointer = [x, y];
      const first = game.hitTestAt(x, y, true);
      const wanted = hoverId(first);
      const changed = wanted !== game.state.hovered ||
        (game.state.hovers || []).length !== (wanted ? 1 : 0) ||
        (wanted && !(game.state.hovers || []).includes(wanted));
      if (changed) {
        game.state.hovered = wanted;
        game.state.hovers = wanted ? [wanted] : [];
        const area = game.hitTestAt(x, y, true);
        game.activeTooltip = area && area.tooltip ? area.tooltip.screen : null;
        game.statusText = area && area.status_message ? area.status_message : "";
        draw();
        return area;
      }
      const area = game.hitTestAt(x, y, true);
      game.activeTooltip = area && area.tooltip ? area.tooltip.screen : null;
      game.statusText = area && area.status_message ? area.status_message : "";
      if (area) draw();
      return area;
    }

    function clearHover() {
      if (!game.state.hovered && !(game.state.hovers || []).length && !game.statusText) return;
      game.state.hovered = null;
      game.state.hovers = [];
      game.activeTooltip = null;
      game.statusText = "";
      draw();
    }

    function findElement(screenKey, elementId) {
      const screen = data.screens[screenKey];
      if (!screen) return null;
      return (screen.elements || []).find((element) => element.id === elementId) || null;
    }

    function parentOriginFor(screenKey, element) {
      const screen = data.screens[screenKey];
      if (!screen) return [0, 0];
      let origin = [screen.rect[0], screen.rect[1]];
      for (const layout of screen.layouts || []) {
        const ctxObj = contextFor(screenKey);
        if (evalConditions(layout.when || [], ctxObj)) {
          origin = [layout.rect[0], layout.rect[1]];
          break;
        }
      }
      const chain = [];
      let current = element.parent;
      let guard = 0;
      while (current && guard++ < 32) {
        const parent = findElement(screenKey, current);
        if (!parent) break;
        chain.push([parent.rect[0], parent.rect[1]]);
        current = parent.parent;
      }
      for (let index = chain.length - 1; index >= 0; index--) {
        origin[0] += chain[index][0];
        origin[1] += chain[index][1];
      }
      return origin;
    }

    function scrollbarCounts(screenKey, element) {
      const screen = data.screens[screenKey];
      if (!screen) return [0, 0];
      const list = (screen.elements || []).find((item) => item.id === element.target);
      if (!list) return [0, 0];
      const source = list.source ? lookupValueIn(data, game.state, screenKey, list.source) : null;
      const rows = Array.isArray(source) ? source.length : 0;
      const visible = list.rows !== undefined && list.rows !== null ? list.rows : rows;
      return [rows, Math.max(0, visible)];
    }

    function scrollbarOffsetValue(screenKey, element) {
      if (element.position && typeof element.position === "object" &&
          hasOwn(element.position, "value")) {
        const value = lookupNumberIn(data, game.state, screenKey, element.position.value);
        if (value !== null) return value;
      }
      if (element.position !== undefined && element.position !== null && typeof element.position === "number") {
        return element.position;
      }
      const travel = element.travel !== undefined && element.travel !== null ? element.travel : 0;
      const [rows, visible] = scrollbarCounts(screenKey, element);
      const top = lookupNumberIn(data, game.state, screenKey, screenKey + ".scroll") ?? 0;
      return scrollbarThumbOffset(travel, rows, visible, top);
    }

    function updateThumbDrag(drag, pointerY) {
      const element = findElement(drag.screen, drag.element);
      if (!element || !element.thumb) return;
      const parent = parentOriginFor(drag.screen, element);
      const travel = Math.max(0, element.travel !== undefined && element.travel !== null ? element.travel : 0);
      const offset = Math.max(0, Math.min(travel,
        pointerY - drag.grab_dy - parent[1] - element.thumb.rect[1]));
      const [rows, visible] = scrollbarCounts(drag.screen, element);
      const maxTop = Math.max(0, rows - visible);
      const row = travel > 0 && maxTop > 0 ? Math.trunc((offset * maxTop) / travel) : 0;
      game.state.values[drag.screen + ".scroll"] = row;
      if (element.position && typeof element.position === "object" &&
          hasOwn(element.position, "value")) {
        game.state.values[element.position.value] = offset;
      }
    }

    function updateSliderDrag(drag, pointerX) {
      const element = findElement(drag.screen, drag.element);
      if (!element || !element.knob) return;
      const parent = parentOriginFor(drag.screen, element);
      const travel = Math.max(0, element.travel !== undefined && element.travel !== null ? element.travel : 0);
      const offset = Math.max(0, Math.min(travel,
        pointerX - drag.grab_dx - parent[0] - element.knob.rect[0]));
      const resolve = (value, fallback) => {
        if (value === undefined || value === null) return fallback;
        if (typeof value === "number") return value;
        if (typeof value === "object" && hasOwn(value, "value")) {
          const found = lookupNumberIn(data, game.state, drag.screen, value.value);
          return found === null ? fallback : found;
        }
        return fallback;
      };
      const min = resolve(element.min, 0);
      const max = resolve(element.max, DEFAULT_BAR_MAX);
      const value = max > min && travel > 0
        ? min + Math.trunc((offset * (max - min)) / travel)
        : min;
      if (element.value) {
        game.state.values[element.value] = value;
        if (element.value === "game.amount_slider_offset") {
          const maxAmount = Math.max(1, lookupNumber("game.amount_max") ?? 1);
          const amount = maxAmount > 1 && travel > 0
            ? Math.trunc((offset * (maxAmount - 1)) / travel) + 1
            : 1;
          game.state.values["game.amount_text"] = String(amount);
        }
      }
    }

    function effectiveDraggable(screenKey) {
      const screen = data.screens[screenKey];
      if (!screen) return null;
      for (const layout of screen.layouts || []) {
        if (conditionsHold(data, game.state, screenKey, layout.when || [], null)) {
          if (layout.draggable) return layout.draggable;
          break;
        }
      }
      return screen.draggable || null;
    }

    function updateWindowDrag(drag, pointerX, pointerY) {
      const screen = data.screens[drag.screen];
      if (!screen) return;
      let nx = pointerX - drag.offset[0];
      let ny = pointerY - drag.offset[1];
      const bounds = effectiveDraggable(drag.screen);
      if (bounds) {
        nx = Math.max(bounds[0], Math.min(Math.max(bounds[0], bounds[2]), nx));
        ny = Math.max(bounds[1], Math.min(Math.max(bounds[1], bounds[3]), ny));
      }
      let effective = [screen.rect[0], screen.rect[1]];
      for (const layout of screen.layouts || []) {
        if (conditionsHold(data, game.state, drag.screen, layout.when || [], null)) {
          effective = [layout.rect[0], layout.rect[1]];
          break;
        }
      }
      const dx = nx - effective[0];
      const dy = ny - effective[1];
      screen.rect[0] += dx;
      screen.rect[1] += dy;
      for (const layout of screen.layouts || []) {
        layout.rect[0] += dx;
        layout.rect[1] += dy;
      }
    }

    function hitPoint(event) {
      const bounds = canvas.getBoundingClientRect();
      return {
        x: Math.floor(((event.clientX - bounds.left) * canvas.width) / bounds.width),
        y: Math.floor(((event.clientY - bounds.top) * canvas.height) / bounds.height),
      };
    }

    function rebuildScreenList() {
      screenList.innerHTML = "";
      const groupOrder = ["Screens", "Panels", "Windows", "Boxes", "Tips"];
      function groupFor(screen) {
        switch (screen.kind) {
          case "screen": return "Screens";
          case "panel":
          case "overlay": return "Panels";
          case "window": return "Windows";
          case "box": return "Boxes";
          case "popup": return "Tips";
          default: return "Panels";
        }
      }
      const groups = new Map(groupOrder.map((title) => [title, []]));
      const keys = Object.keys(data.screens).sort((left, right) =>
        screenLabel(left).localeCompare(screenLabel(right)));
      for (const key of keys) {
        const title = groupFor(data.screens[key]);
        if (!groups.has(title)) groups.set(title, []);
        groups.get(title).push(key);
      }
      for (const title of groupOrder) {
        const keysInGroup = groups.get(title) || [];
        if (!keysInGroup.length) continue;
        const heading = document.createElement("div");
        heading.className = "screen-group-title";
        heading.textContent = title;
        screenList.appendChild(heading);
        for (const key of keysInGroup) {
          const item = document.createElement("button");
          item.type = "button";
          item.className = "screen-item";
          item.dataset.key = key;
          item.textContent = screenLabel(key);
          screenList.appendChild(item);
        }
      }
    }

    function markSelectedScreen() {
      for (const item of screenList.querySelectorAll(".screen-item")) {
        item.classList.toggle("active", item.dataset.key === game.viewKey);
      }
    }

    function rebuildPreviewList() {
      const screen = data.screens[game.viewKey];
      const previews = screen && screen.previews ? screen.previews : [];
      previewSelect.innerHTML = "";
      const play = document.createElement("option");
      play.value = "";
      play.textContent = "Play from samples";
      previewSelect.appendChild(play);
      previews.forEach((preview, index) => {
        const option = document.createElement("option");
        option.value = String(index);
        option.textContent = preview.name;
        previewSelect.appendChild(option);
      });
      previewSelect.value = "";
    }

    function startGame(key) {
      game.startGame(key);
      lastViewKey = game.viewKey;
      rebuildPreviewList();
      markSelectedScreen();
      draw();
    }

    function jumpToScreen(key) {
      startGame(key);
    }

    function afterAction(beforeView) {
      if (game.viewKey !== beforeView) {
        lastViewKey = game.viewKey;
        rebuildPreviewList();
        markSelectedScreen();
      }
      draw();
    }

    function runAction(area, actionKey) {
      const before = game.viewKey;
      game.fireAction(actionKey ? { ...area, action: actionKey } : area);
      afterAction(before);
    }

    let zoomTouched = false;

    function updateScale() {
      const styles = getComputedStyle(mainArea);
      const stageStyles = getComputedStyle(stage);
      const padX = parseFloat(styles.paddingLeft || "0") + parseFloat(styles.paddingRight || "0");
      const padY = parseFloat(styles.paddingTop || "0") + parseFloat(styles.paddingBottom || "0");
      const gap = parseFloat(stageStyles.rowGap || stageStyles.gap || "4") || 4;
      const infoHeight = infoLine.offsetHeight || 20;
      const availW = Math.max(1, mainArea.clientWidth - padX - 4);
      const availH = Math.max(1, mainArea.clientHeight - padY - infoHeight - gap - 4);
      const fit = fitZoom(availW, availH);
      if (zoomSelect && !zoomTouched) zoomSelect.value = String(fit);
      let scale = zoomSelect ? Number(zoomSelect.value) : fit;
      if (scale !== 1 && scale !== 2) scale = fit;
      document.documentElement.style.setProperty("--scale", String(scale));
    }

    function requestedScreen() {
      try {
        const params = new URLSearchParams(window.location.search || "");
        const fromQuery = params.get("screen");
        if (fromQuery && data.screens[fromQuery]) return fromQuery;
        const hash = decodeURIComponent((window.location.hash || "").replace(/^#/, ""));
        if (hash && data.screens[hash]) return hash;
      } catch (error) {
        void error;
      }
      return null;
    }

    updateScale();
    preloadImages(() => {
      rebuildScreenList();
      const startKey = requestedScreen() || initialScreen(data);
      if (resetButton) resetButton.textContent = screenLabel(startKey);
      startGame(startKey);

      screenList.addEventListener("click", (event) => {
        const button = event.target.closest(".screen-item");
        if (!button) return;
        jumpToScreen(button.dataset.key);
      });
      previewSelect.addEventListener("change", () => {
        if (previewSelect.value === "") {
          startGame(game.viewKey);
          return;
        }
        const screen = data.screens[game.viewKey];
        const previews = screen && screen.previews ? screen.previews : [];
        const preview = previews[Number(previewSelect.value)];
        if (!preview) return;
        game.resetWindows();
        game.state = forPreview(data, game.viewKey, preview);
        game.activeTooltip = null;
        game.statusText = "";
        game.lastActionKey = null;
        windowDrag = null;
        thumbDrag = null;
        sliderDrag = null;
        draw();
      });
      if (resetButton) {
        resetButton.addEventListener("click", () => startGame(initialScreen(data)));
      }
      canvas.addEventListener("mousemove", (event) => {
        const { x, y } = hitPoint(event);
        game.pointer = [x, y];
        if (windowDrag) {
          dragMoved = true;
          updateWindowDrag(windowDrag, x, y);
          draw();
          return;
        }
        if (thumbDrag) {
          dragMoved = true;
          updateThumbDrag(thumbDrag, y);
          draw();
          return;
        }
        if (sliderDrag) {
          dragMoved = true;
          updateSliderDrag(sliderDrag, x);
          draw();
          return;
        }
        const area = updateHover(x, y);
        canvas.style.cursor = area && (area.action || area.drag) ? "pointer" : "default";
      });
      canvas.addEventListener("mousedown", (event) => {
        if (event.button !== 0) return;
        const { x, y } = hitPoint(event);
        game.pointer = [x, y];
        game.state.pointer = [x, y];
        pointerDown = true;
        dragMoved = false;
        const area = game.hitTestAt(x, y, false);
        if (!area) return;
        game.state.pressed = hoverId(area);
        const screenKey = area.screen || game.topScreen();
        if (area.drag === "window" && data.screens[screenKey]) {
          const screen = data.screens[screenKey];
          windowDrag = {
            screen: screenKey,
            offset: [x - screen.rect[0], y - screen.rect[1]],
          };
        } else if (area.part === "thumb") {
          const element = findElement(screenKey, area.element);
          if (element && element.thumb) {
            const parent = parentOriginFor(screenKey, element);
            const current = scrollbarOffsetValue(screenKey, element);
            thumbDrag = {
              screen: screenKey,
              element: area.element,
              grab_dy: y - (parent[1] + element.thumb.rect[1] + current),
            };
          }
        } else if (area.part === "knob") {
          const element = findElement(screenKey, area.element);
          if (element && element.knob) {
            const parent = parentOriginFor(screenKey, element);
            const current = (() => {
              const resolve = (value, fallback) => {
                if (value === undefined || value === null) return fallback;
                if (typeof value === "number") return value;
                if (typeof value === "object" && hasOwn(value, "value")) {
                  const found = lookupNumberIn(data, game.state, screenKey, value.value);
                  return found === null ? fallback : found;
                }
                return fallback;
              };
              const min = resolve(element.min, 0);
              const max = resolve(element.max, DEFAULT_BAR_MAX);
              const value = element.value ? (lookupNumber(element.value) ?? min) : min;
              const travel = element.travel !== undefined && element.travel !== null ? element.travel : 0;
              return max > min ? Math.trunc(((value - min) / (max - min)) * travel) : 0;
            })();
            sliderDrag = {
              screen: screenKey,
              element: area.element,
              grab_dx: x - (parent[0] + element.knob.rect[0] + current),
            };
          }
        } else {
          pendingClick = area;
        }
        draw();
      });
      canvas.addEventListener("mouseup", (event) => {
        if (event.button !== 0) return;
        const { x, y } = hitPoint(event);
        const hadDrag = windowDrag || thumbDrag || sliderDrag;
        if (hadDrag) {
          windowDrag = null;
          thumbDrag = null;
          sliderDrag = null;
        }
        game.state.pressed = null;
        pointerDown = false;
        if (!dragMoved) {
          const area = hadDrag ? null : (pendingClick || game.hitTestAt(x, y, false));
          if (area) {
            if (area.action) {
              runAction(area);
            } else if (game.state.focused !== area.element) {
              game.state.focused = area.element;
              draw();
            }
          }
        }
        pendingClick = null;
        if (typeof x === "number" && typeof y === "number") {
          updateHover(x, y);
        }
      });
      canvas.addEventListener("dblclick", (event) => {
        const { x, y } = hitPoint(event);
        const area = game.hitTestAt(x, y, false);
        if (area && area.double_action) {
          runAction(area, area.double_action);
        }
      });
      canvas.addEventListener("contextmenu", (event) => {
        event.preventDefault();
        const { x, y } = hitPoint(event);
        const area = game.hitTestAt(x, y, false);
        if (area && area.right_action) {
          runAction(area, area.right_action);
        }
      });
      canvas.addEventListener("mouseleave", () => {
        if (windowDrag || thumbDrag || sliderDrag || pointerDown) return;
        clearHover();
      });
      canvas.addEventListener("wheel", (event) => {
        const { x, y } = hitPoint(event);
        event.preventDefault();
        const before = game.viewKey;
        game.wheelAt(x, y, event.deltaY > 0 ? 1 : -1);
        afterAction(before);
      }, { passive: false });
      canvas.tabIndex = 0;
      window.addEventListener("keydown", (event) => {
        if (event.key === "Escape") {
          const screens = game.sortedOpenScreens();
          for (let index = screens.length - 1; index >= 0; index--) {
            const screen = data.screens[screens[index]];
            if (screen && ["window", "box", "popup"].includes(screen.kind)) {
              const before = game.viewKey;
              game.closeScreen(screens[index]);
              afterAction(before);
              break;
            }
          }
          if (!screens.some((key) => {
            const screen = data.screens[key];
            return screen && ["window", "box", "popup"].includes(screen.kind);
          })) {
            game.state.focused = null;
            draw();
          }
        }
      });
      if (zoomSelect) {
        zoomSelect.addEventListener("change", () => {
          zoomTouched = true;
          updateScale();
        });
      }
      window.addEventListener("resize", () => {
        updateScale();
      });
    });
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", start);
  } else {
    start();
  }
})(typeof globalThis !== "undefined" ? globalThis : window);

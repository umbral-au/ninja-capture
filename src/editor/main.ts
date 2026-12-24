// The annotation editor. Rust hands over the cropped PNG; everything drawn
// here stays in `shapes` and is re-rendered from the bitmap on every change,
// so undo is a matter of dropping the last snapshot.

import { listen } from "@tauri-apps/api/event";
import {
  appInfo,
  closeEditor,
  editorDraft,
  exportAction,
  exportPng,
  fetchBitmap,
  getSettings,
  getToolkit,
  keepCapture,
  namingTokens,
  onEditorClose,
  pickSaveDir,
  previewFileName,
  setSettings,
  setToolkit,
  startCapture,
  updateDraft,
  type ExportAction,
  type Exports,
  type Settings,
} from "../shared/ipc";

interface Stroke {
  color: string;
  width: number;
}

interface BoxShape extends Stroke {
  kind: "arrow" | "line" | "rect" | "ellipse" | "blur" | "redact";
  x1: number;
  y1: number;
  x2: number;
  y2: number;
}

interface PathShape extends Stroke {
  kind: "pen" | "highlight";
  points: number[];
}

interface TextShape extends Stroke {
  kind: "text";
  x: number;
  y: number;
  text: string;
}

interface StepShape extends Stroke {
  kind: "step";
  x: number;
  y: number;
  n: number;
}

type Shape = BoxShape | PathShape | TextShape | StepShape;
type Tool = Shape["kind"];

const TOOL_KEYS: Record<string, Tool> = {
  a: "arrow",
  l: "line",
  r: "rect",
  e: "ellipse",
  p: "pen",
  h: "highlight",
  t: "text",
  n: "step",
  b: "blur",
  d: "redact",
};

const $ = <T extends HTMLElement>(id: string): T => {
  const element = document.getElementById(id);
  if (!element) throw new Error(`missing #${id}`);
  return element as T;
};

const stage = $<HTMLElement>("stage");
const empty = $<HTMLDivElement>("empty");
const wrap = $<HTMLDivElement>("canvas-wrap");
const canvas = $<HTMLCanvasElement>("canvas");
const textInput = $<HTMLTextAreaElement>("text-input");
const statusText = $<HTMLSpanElement>("status-text");
const dimensions = $<HTMLSpanElement>("dimensions");
const widthInput = $<HTMLInputElement>("width");
const customColor = $<HTMLInputElement>("custom-color");
const ctx = canvas.getContext("2d")!;
const offscreen = document.createElement("canvas");
const outputs = ["copy", "save", "save-as", "handoff"] as const;

let bitmap: ImageBitmap | null = null;
let captureId: number | null = null;
let loadVersion = 0;
let shapes: Shape[] = [];
let history: Shape[][] = [];
let future: Shape[][] = [];
/** The mark being drawn, by a pointer or with the arrow keys (`KEYBOARD`). */
let draft: { pointerId: number; shape: BoxShape | PathShape } | null = null;
const KEYBOARD = -1;
/** Copies of this capture that already left. */
let left: Exports = { clipboard: false, files: [] };
/** Changes reach Rust one after the other, so an old one never wins. */
let syncing: Promise<unknown> = Promise.resolve();
/** The marks whose finished picture Rust already has. */
let pressed: string | null = null;
let tool: Tool = "arrow";
let color = "#ff3b30";
let strokeWidth = 4;
/** Image pixels per nominal point, so strokes look the same on a Retina crop. */
let unit = 1;
let textAnchor: { x: number; y: number } | null = null;
let busy = false;
let settings: Settings | null = null;
let prefsTimer: number | undefined;

// ---------- geometry ----------

function normalize(shape: BoxShape): { x: number; y: number; w: number; h: number } {
  const x = Math.min(shape.x1, shape.x2);
  const y = Math.min(shape.y1, shape.y2);
  return { x, y, w: Math.abs(shape.x2 - shape.x1), h: Math.abs(shape.y2 - shape.y1) };
}

function toImage(event: PointerEvent | MouseEvent): { x: number; y: number } {
  const rect = canvas.getBoundingClientRect();
  return {
    x: Math.max(0, Math.min(canvas.width, (event.clientX - rect.left) * canvas.width / rect.width)),
    y: Math.max(0, Math.min(canvas.height, (event.clientY - rect.top) * canvas.height / rect.height)),
  };
}

function fontSize(width: number): number {
  return (10 + width * 3) * unit;
}

function isLight(hex: string): boolean {
  const value = hex.replace("#", "");
  const r = parseInt(value.slice(0, 2), 16);
  const g = parseInt(value.slice(2, 4), 16);
  const b = parseInt(value.slice(4, 6), 16);
  return (r * 299 + g * 587 + b * 114) / 1000 > 150;
}

// ---------- rendering ----------

function drawShape(shape: Shape): void {
  ctx.save();
  ctx.strokeStyle = shape.color;
  ctx.fillStyle = shape.color;
  ctx.lineWidth = shape.width * unit;
  ctx.lineCap = "round";
  ctx.lineJoin = "round";

  switch (shape.kind) {
    case "rect": {
      const { x, y, w, h } = normalize(shape);
      ctx.strokeRect(x, y, w, h);
      break;
    }
    case "ellipse": {
      const { x, y, w, h } = normalize(shape);
      ctx.beginPath();
      ctx.ellipse(x + w / 2, y + h / 2, w / 2, h / 2, 0, 0, Math.PI * 2);
      ctx.stroke();
      break;
    }
    case "line": {
      ctx.beginPath();
      ctx.moveTo(shape.x1, shape.y1);
      ctx.lineTo(shape.x2, shape.y2);
      ctx.stroke();
      break;
    }
    case "arrow": {
      const dx = shape.x2 - shape.x1;
      const dy = shape.y2 - shape.y1;
      const length = Math.hypot(dx, dy);
      if (length < 1) break;
      const angle = Math.atan2(dy, dx);
      const head = Math.max(12 * unit, ctx.lineWidth * 3.5);
      const bodyEnd = length - head * 0.7;
      ctx.beginPath();
      ctx.moveTo(shape.x1, shape.y1);
      ctx.lineTo(shape.x1 + Math.cos(angle) * bodyEnd, shape.y1 + Math.sin(angle) * bodyEnd);
      ctx.stroke();
      ctx.beginPath();
      ctx.moveTo(shape.x2, shape.y2);
      ctx.lineTo(
        shape.x2 - head * Math.cos(angle - Math.PI / 6),
        shape.y2 - head * Math.sin(angle - Math.PI / 6),
      );
      ctx.lineTo(
        shape.x2 - head * Math.cos(angle + Math.PI / 6),
        shape.y2 - head * Math.sin(angle + Math.PI / 6),
      );
      ctx.closePath();
      ctx.fill();
      break;
    }
    case "pen":
    case "highlight": {
      if (shape.kind === "highlight") {
        ctx.lineWidth = shape.width * unit * 3;
        ctx.globalAlpha = 0.4;
        ctx.globalCompositeOperation = "multiply";
        ctx.lineCap = "butt";
      }
      const points = shape.points;
      if (points.length < 4) {
        ctx.beginPath();
        ctx.arc(points[0] ?? 0, points[1] ?? 0, ctx.lineWidth / 2, 0, Math.PI * 2);
        ctx.fill();
        break;
      }
      ctx.beginPath();
      ctx.moveTo(points[0] ?? 0, points[1] ?? 0);
      for (let i = 2; i < points.length; i += 2) {
        ctx.lineTo(points[i] ?? 0, points[i + 1] ?? 0);
      }
      ctx.stroke();
      break;
    }
    case "text": {
      const size = fontSize(shape.width);
      ctx.font = `700 ${size}px system-ui, -apple-system, "Segoe UI", sans-serif`;
      ctx.textBaseline = "top";
      ctx.lineJoin = "round";
      ctx.lineWidth = Math.max(2, size / 7);
      ctx.strokeStyle = isLight(shape.color) ? "rgba(0,0,0,0.75)" : "rgba(255,255,255,0.85)";
      const lines = shape.text.split("\n");
      lines.forEach((line, i) => {
        const y = shape.y + i * size * 1.2;
        ctx.strokeText(line, shape.x, y);
        ctx.fillText(line, shape.x, y);
      });
      break;
    }
    case "step": {
      const radius = (10 + shape.width) * unit;
      ctx.beginPath();
      ctx.arc(shape.x, shape.y, radius, 0, Math.PI * 2);
      ctx.fill();
      ctx.lineWidth = Math.max(1.5 * unit, radius / 8);
      ctx.strokeStyle = isLight(shape.color) ? "#111" : "#fff";
      ctx.stroke();
      ctx.fillStyle = isLight(shape.color) ? "#111" : "#fff";
      ctx.font = `700 ${radius * 1.15}px system-ui, -apple-system, "Segoe UI", sans-serif`;
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.fillText(String(shape.n), shape.x, shape.y + radius * 0.05);
      break;
    }
    case "redact": {
      if (shape.x1 === shape.x2 || shape.y1 === shape.y2) break;
      // Cover every touched image pixel. Fractional edges would blend with the source.
      const left = Math.floor(Math.min(shape.x1, shape.x2));
      const top = Math.floor(Math.min(shape.y1, shape.y2));
      const right = Math.ceil(Math.max(shape.x1, shape.x2));
      const bottom = Math.ceil(Math.max(shape.y1, shape.y2));
      ctx.fillStyle = "#121413";
      ctx.fillRect(left, top, right - left, bottom - top);
      break;
    }
    case "blur": {
      const { x, y, w, h } = normalize(shape);
      if (w < 1 || h < 1) {
        break;
      }
      const block = Math.max(4 * unit, Math.min(40 * unit, Math.min(w, h) / 6));
      const sw = Math.max(1, Math.ceil(w / block));
      const sh = Math.max(1, Math.ceil(h / block));
      offscreen.width = sw;
      offscreen.height = sh;
      const off = offscreen.getContext("2d")!;
      off.imageSmoothingEnabled = true;
      off.clearRect(0, 0, sw, sh);
      // Pixelate whatever is already composited under the box, image and
      // earlier annotations alike, so ordering behaves like a real editor.
      off.drawImage(canvas, x, y, w, h, 0, 0, sw, sh);
      ctx.imageSmoothingEnabled = false;
      ctx.drawImage(offscreen, 0, 0, sw, sh, x, y, w, h);
      ctx.imageSmoothingEnabled = true;
      if (draft?.shape === shape) {
        ctx.strokeStyle = "rgba(255,255,255,0.8)";
        ctx.lineWidth = unit;
        ctx.setLineDash([4 * unit, 4 * unit]);
        ctx.strokeRect(x, y, w, h);
      }
      break;
    }
  }
  ctx.restore();
}

function render(): void {
  if (!bitmap) return;
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  ctx.globalAlpha = 1;
  ctx.globalCompositeOperation = "source-over";
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  ctx.drawImage(bitmap, 0, 0);
  const layers = draft ? [...shapes, draft.shape] : shapes;
  const masks = layers.filter((shape) => shape.kind === "redact");
  // Blur samples the canvas. Mask first so it cannot spread covered pixels
  // outside a redaction, then finish with solid masks above every annotation.
  if (masks.length && layers.some((shape) => shape.kind === "blur")) {
    for (const mask of masks) drawShape(mask);
  }
  for (const shape of layers) {
    if (shape.kind !== "redact") drawShape(shape);
  }
  for (const mask of masks) drawShape(mask);
}

/** Size the canvas element to fit the stage without exceeding 1:1 pixels. */
function fit(): void {
  if (!bitmap) return;
  const dpr = window.devicePixelRatio || 1;
  const naturalW = bitmap.width / dpr;
  const naturalH = bitmap.height / dpr;
  const availW = stage.clientWidth - 32;
  const availH = stage.clientHeight - 32;
  const scale = Math.min(1, availW / naturalW, availH / naturalH);
  canvas.style.width = `${Math.max(1, Math.floor(naturalW * scale))}px`;
  canvas.style.height = `${Math.max(1, Math.floor(naturalH * scale))}px`;
  positionText();
}

// Moving a window between displays can change its scale without a resize.
// Each query stops matching when we leave its scale, so watch the new one.
function watchDisplayScale(): void {
  const resolution = window.matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
  resolution.addEventListener("change", () => {
    fit();
    watchDisplayScale();
  }, { once: true });
}

// ---------- history ----------

interface Draft {
  marks: Shape[];
  frames: number[][];
  current: number;
}

// Undo snapshots share immutable shapes. Store even a long pen stroke just once.
function serializeDraft(): string | null {
  if (!shapes.length && !history.length && !future.length) return null;
  const indices = new Map<Shape, number>();
  const frames = [...history, shapes, ...future].map(frame => frame.map(shape => {
    if (!indices.has(shape)) indices.set(shape, indices.size);
    return indices.get(shape)!;
  }));
  return JSON.stringify({ marks: [...indices.keys()], frames, current: history.length } satisfies Draft);
}

function restoreDraft(serialized: string): void {
  const saved: Draft = JSON.parse(serialized);
  const frames = saved.frames.map(frame => frame.map(i => {
    const mark = saved.marks[i];
    if (!mark) throw new Error("Missing annotation");
    return mark;
  }));
  const current = frames[saved.current];
  if (!current) throw new Error("Missing draft");
  shapes = current;
  history = frames.slice(0, saved.current);
  future = frames.slice(saved.current + 1);
}

function syncDraft(): void {
  const id = captureId;
  if (id === null) return;
  const marks = serializeDraft();
  syncing = syncing.then(() => updateDraft(id, marks)).catch(() => {
    // Copy, Save and closing send the marks again and report a failure.
  });
}

/**
 * Give the shelf the finished picture that goes with the marks. Without it the
 * marks are still there, and the shelf asks to open the capture again.
 */
async function putAway(): Promise<void> {
  cancelDraft();
  finishText();
  const id = captureId;
  const marks = serializeDraft();
  if (id === null || marks === null || marks === pressed) return;
  try {
    const [picture] = await Promise.all([toPng(), syncing]);
    await keepCapture(picture, id, marks);
    if (id === captureId) pressed = marks;
  } catch (error) {
    console.error(error);
  }
}

async function closeDraft(keep = false): Promise<void> {
  const id = captureId;
  await putAway();
  // Another capture took its place meanwhile. This one is on the shelf, and
  // nobody asked to close that one.
  if (id !== captureId) return;
  try {
    await closeEditor(id, serializeDraft(), keep);
  } catch (error) {
    setStatus(`Could not close. Your edits are still here. ${String(error)}`);
  }
}

function snapshot(): void {
  history.push(shapes.slice());
  future = [];
  if (history.length > 200) history.shift();
}

function undo(): void {
  if (draft || busy) return;
  const previous = history.pop();
  if (!previous) return;
  future.push(shapes);
  const uncovered = masksIn(shapes) > masksIn(previous);
  shapes = previous;
  changed();
  setStatus(uncovered ? "Undone. The cover is gone, so what was under it shows again." : "Undone");
}

function redo(): void {
  if (draft || busy) return;
  const next = future.pop();
  if (!next) return;
  history.push(shapes);
  shapes = next;
  changed();
  setStatus("Redone");
}

function masksIn(marks: Shape[]): number {
  return marks.filter((shape) => shape.kind === "redact").length;
}

function changed(): void {
  // The shelf drops the picture with every change, also when the marks end up
  // as they were.
  pressed = null;
  render();
  updateActions();
  syncDraft();
}

function updateActions(): void {
  const locked = !bitmap || busy || draft !== null;
  $<HTMLButtonElement>("undo").disabled = locked || history.length === 0;
  $<HTMLButtonElement>("redo").disabled = locked || future.length === 0;
  $<HTMLButtonElement>("clear").disabled = locked || shapes.length === 0;
  for (const id of [...outputs, "keep"]) $<HTMLButtonElement>(id).disabled = locked;
}

function commit(shape: Shape): void {
  snapshot();
  shapes = [...shapes, shape];
  changed();
  setStatus(shape.kind === "redact" ? redactionStatus() : "Ready");
}

/** What a new cover cannot reach: the copies that left without it. */
function redactionStatus(): string {
  const without = [];
  if (left.clipboard) {
    without.push("The picture you copied does not have it. Copy again to replace it.");
  }
  if (left.files.length > 0) {
    without.push(`Saved without it, so delete what you do not want: ${left.files.join(", ")}`);
  }
  if (without.length === 0) return "Redaction applied. Check the image before exporting.";
  return `Redaction applied here only. ${without.join(" ")}`;
}

// ---------- tools ----------

/** Persist the last used tool, colour and width, debounced. */
function rememberPrefs(): void {
  if (!settings) return;
  settings.editor = { tool, color, width: strokeWidth };
  window.clearTimeout(prefsTimer);
  const snapshotSettings = { ...settings, editor: { ...settings.editor } };
  prefsTimer = window.setTimeout(() => {
    setSettings(snapshotSettings).catch(() => {
      // A failed preference write is not worth interrupting the user.
    });
  }, 400);
}

const tools = $<HTMLDivElement>("tools");
const toolButtons = tools.querySelectorAll<HTMLButtonElement>("[data-tool]");

function showAllTools(all: boolean): void {
  tools.classList.toggle("compact", !all);
  $("more").setAttribute("aria-expanded", String(all));
}

function setTool(next: Tool): void {
  finishText();
  tool = next;
  toolButtons.forEach((button) => {
    const active = button.dataset.tool === next;
    button.classList.toggle("active", active);
    button.setAttribute("aria-pressed", String(active));
    // The tool in use is never hidden.
    if (active && "extra" in button.dataset) showAllTools(true);
  });
  $("colors").querySelectorAll<HTMLButtonElement | HTMLInputElement>("button, input").forEach((control) => {
    control.disabled = next === "redact";
  });
  widthInput.disabled = next === "redact";
  canvas.className = `tool-${next}`;
  rememberPrefs();
}

function setColor(next: string): void {
  color = next;
  customColor.value = next;
  document.querySelectorAll<HTMLButtonElement>(".swatch").forEach((button) => {
    button.classList.toggle("active", button.dataset.color === next);
  });
  if (textAnchor) textInput.style.color = next;
  rememberPrefs();
}

function nextStep(): number {
  return shapes.reduce((max, s) => (s.kind === "step" ? Math.max(max, s.n) : max), 0) + 1;
}

function constrain(shape: BoxShape, shift: boolean): void {
  if (!shift) return;
  const dx = shape.x2 - shape.x1;
  const dy = shape.y2 - shape.y1;
  if (shape.kind !== "line" && shape.kind !== "arrow") {
    const side = Math.max(Math.abs(dx), Math.abs(dy));
    shape.x2 = shape.x1 + Math.sign(dx || 1) * side;
    shape.y2 = shape.y1 + Math.sign(dy || 1) * side;
  } else {
    const angle = Math.round(Math.atan2(dy, dx) / (Math.PI / 4)) * (Math.PI / 4);
    const length = Math.hypot(dx, dy);
    shape.x2 = shape.x1 + Math.cos(angle) * length;
    shape.y2 = shape.y1 + Math.sin(angle) * length;
  }
}

canvas.addEventListener("pointerdown", (event) => {
  if (!bitmap || draft || busy || event.button !== 0) return;
  const p = toImage(event);
  if (tool === "text") {
    if (textAnchor) {
      finishText();
      return;
    }
    beginText(p);
    return;
  }
  finishText();
  if (tool === "step") {
    commit({ kind: "step", x: p.x, y: p.y, n: nextStep(), color, width: strokeWidth });
    return;
  }
  canvas.setPointerCapture(event.pointerId);
  draft = {
    pointerId: event.pointerId,
    shape: tool === "pen" || tool === "highlight"
      ? { kind: tool, points: [p.x, p.y], color, width: strokeWidth }
      : { kind: tool, x1: p.x, y1: p.y, x2: p.x, y2: p.y, color, width: strokeWidth },
  };
  updateActions();
  setStatus("Finish drawing before exporting. Esc cancels this mark.");
  render();
});

function extendMark(current: BoxShape | PathShape, event: PointerEvent): void {
  const p = toImage(event);
  if ("points" in current) {
    current.points.push(p.x, p.y);
  } else {
    current.x2 = p.x;
    current.y2 = p.y;
    constrain(current, event.shiftKey);
  }
}

// The same press would go on to focus the picture, and losing the focus closes
// the text field it just opened.
canvas.addEventListener("mousedown", (event) => {
  if (textAnchor) event.preventDefault();
});

canvas.addEventListener("pointermove", (event) => {
  if (draft?.pointerId !== event.pointerId) return;
  extendMark(draft.shape, event);
  render();
});

canvas.addEventListener("pointerup", (event) => {
  if (event.button !== 0 || draft?.pointerId !== event.pointerId) return;
  const finished = draft.shape;
  draft = null;
  if ("points" in finished) {
    commit(finished);
    return;
  }
  extendMark(finished, event);
  finishBox(finished);
});

function finishBox(finished: BoxShape): void {
  const { w, h } = normalize(finished);
  const isLine = finished.kind === "line" || finished.kind === "arrow";
  const validBox = finished.kind === "redact" ? w > 0 && h > 0 : Math.min(w, h) >= 3;
  if (isLine ? Math.hypot(w, h) >= 3 : validBox) {
    commit(finished);
  } else {
    updateActions();
    setStatus("Mark too small. Drag to draw.");
    render();
  }
}

/** Put the chosen mark in the middle of the picture, for the arrow keys. */
function placeMark(): void {
  if (!bitmap || busy || draft) return;
  finishText();
  const center = { x: canvas.width / 2, y: canvas.height / 2 };
  if (tool === "text") {
    beginText(center);
  } else if (tool === "step") {
    commit({ kind: "step", ...center, n: nextStep(), color, width: strokeWidth });
  } else if (tool === "pen" || tool === "highlight") {
    setStatus("Draw this one with a pointer, or pick another tool.");
  } else {
    const [w, h] = [canvas.width / 5, canvas.height / 8];
    draft = {
      pointerId: KEYBOARD,
      shape: {
        kind: tool, x1: center.x - w, y1: center.y - h, x2: center.x + w, y2: center.y + h,
        color, width: strokeWidth,
      },
    };
    updateActions();
    setStatus("Arrows move the mark, with Shift they resize it. Return applies it, Esc cancels it.");
    render();
  }
}

const ARROWS: Record<string, [number, number]> = {
  ArrowLeft: [-1, 0],
  ArrowRight: [1, 0],
  ArrowUp: [0, -1],
  ArrowDown: [0, 1],
};

/** Move or resize the mark, by one pixel with Alt, and keep it on the picture. */
function nudge(shape: BoxShape, [across, down]: [number, number], event: KeyboardEvent): void {
  const step = event.altKey ? 1 : 8 * unit;
  const clamp = (value: number, low: number, high: number) => Math.min(Math.max(value, low), high);
  if (event.shiftKey) {
    shape.x2 = clamp(shape.x2 + across * step, 0, canvas.width);
    shape.y2 = clamp(shape.y2 + down * step, 0, canvas.height);
  } else {
    const { x, y, w, h } = normalize(shape);
    const dx = clamp(x + across * step, 0, canvas.width - w) - x;
    const dy = clamp(y + down * step, 0, canvas.height - h) - y;
    shape.x1 += dx;
    shape.x2 += dx;
    shape.y1 += dy;
    shape.y2 += dy;
  }
  render();
}

function cancelDraft(): void {
  if (!draft) return;
  draft = null;
  updateActions();
  setStatus("Mark cancelled");
  render();
}

for (const type of ["pointercancel", "lostpointercapture"] as const) {
  canvas.addEventListener(type, (event) => {
    if (draft?.pointerId === event.pointerId) cancelDraft();
  });
}
window.addEventListener("blur", cancelDraft);

// ---------- text ----------

function beginText(p: { x: number; y: number }): void {
  textAnchor = p;
  textInput.hidden = false;
  textInput.value = "";
  textInput.style.color = color;
  positionText();
  textInput.focus();
}

function positionText(): void {
  if (!textAnchor) return;
  const rect = canvas.getBoundingClientRect();
  const scale = rect.width / canvas.width;
  textInput.style.left = `${canvas.offsetLeft + textAnchor.x * scale}px`;
  textInput.style.top = `${canvas.offsetTop + textAnchor.y * rect.height / canvas.height}px`;
  textInput.style.fontSize = `${fontSize(strokeWidth) * scale}px`;
  autosizeText();
}

function autosizeText(): void {
  textInput.rows = Math.max(1, textInput.value.split("\n").length);
  textInput.style.width = "auto";
  textInput.style.width = `${textInput.scrollWidth + 8}px`;
}

function finishText(): void {
  if (!textAnchor) return;
  const text = textInput.value.replace(/\s+$/, "");
  const anchor = textAnchor;
  textAnchor = null;
  textInput.hidden = true;
  textInput.value = "";
  if (text.trim()) {
    commit({ kind: "text", x: anchor.x, y: anchor.y, text, color, width: strokeWidth });
  }
}

function cancelText(): void {
  textAnchor = null;
  textInput.hidden = true;
  textInput.value = "";
}

textInput.addEventListener("input", autosizeText);
textInput.addEventListener("keydown", (event) => {
  if (event.key === "Enter" && !event.shiftKey) {
    event.preventDefault();
    finishText();
  } else if (event.key === "Escape") {
    event.preventDefault();
    cancelText();
  }
  event.stopPropagation();
});
textInput.addEventListener("blur", () => finishText());

// ---------- export ----------

function setStatus(text: string, path?: string | null): void {
  statusText.textContent = text;
  if (path) {
    const link = document.createElement("a");
    link.href = "#";
    link.textContent = ` ${path}`;
    link.title = "Show in folder";
    link.addEventListener("click", (event) => {
      event.preventDefault();
      void exportAction("reveal");
    });
    statusText.append(link);
  }
}

/** The canvas as it is now; later changes do not reach the picture. */
async function toPng(): Promise<Blob> {
  finishText();
  render();
  return new Promise((resolve, reject) => {
    canvas.toBlob((blob) => (blob ? resolve(blob) : reject(new Error("encode failed"))), "image/png");
  });
}

async function doExport(action: ExportAction): Promise<void> {
  const sourceId = captureId;
  if (!bitmap || busy || draft || sourceId === null) return;
  busy = true;
  updateActions();
  setStatus(action === "copy" ? "Copying…" : "Saving…");
  try {
    // Unfinished words become a mark first, so both hold the same marks.
    finishText();
    const marks = serializeDraft();
    const [picture] = await Promise.all([toPng(), syncing]);
    const result = await exportPng(picture, action, sourceId, marks);
    if (sourceId !== captureId) return;
    pressed = marks;
    if (result.action === "copy") left.clipboard = true;
    else if (result.picture) left.files.push(result.picture);
    if (result.close) {
      await closeDraft();
      return;
    }
    switch (result.action) {
      case "copy":
        setStatus("Copied to clipboard");
        break;
      case "handoff":
        setStatus("Attachment ready — in Axio, choose Start Codex with Capture", result.path);
        break;
      case "save":
      case "save-as":
        setStatus("Saved", result.path);
        break;
      case "cancelled":
        setStatus("Save cancelled");
        break;
      default:
        setStatus("Done");
    }
  } catch (error) {
    if (sourceId === captureId) setStatus(`Failed: ${String(error)}`);
  } finally {
    busy = false;
    updateActions();
  }
}

// ---------- loading ----------

async function load(): Promise<void> {
  const version = ++loadVersion;
  let saved;
  try {
    saved = await editorDraft();
  } catch {
    if (version === loadVersion && bitmap) setStatus("Could not check for a new capture");
    return;
  }
  if (version !== loadVersion || !saved || saved.id === captureId) return;
  // Takes its copy of the picture and the marks before they are replaced.
  void putAway();
  bitmap?.close();
  bitmap = null;
  captureId = null;
  wrap.hidden = true;
  updateActions();
  try {
    const next = await fetchBitmap("editor_image", { captureId: saved.id });
    if (version !== loadVersion) {
      next.close();
      return;
    }
    bitmap = next;
    captureId = saved.id;
    left = { ...saved.exports, files: [...saved.exports.files] };
    pressed = null;
    resetForBitmap(saved.draft);
    setStatus(saved.draft ? "Draft restored" : "Captured");
  } catch {
    if (version !== loadVersion) return;
    bitmap?.close();
    bitmap = null;
    captureId = null;
    empty.hidden = false;
    wrap.hidden = true;
    updateActions();
    setStatus("Could not load the capture");
  }
}

function resetForBitmap(saved: string | null = null): void {
  if (!bitmap) return;
  shapes = [];
  history = [];
  future = [];
  draft = null;
  cancelText();
  if (saved) restoreDraft(saved);
  updateActions();
  canvas.width = bitmap.width;
  canvas.height = bitmap.height;
  unit = Math.max(1, Math.min(3, Math.round(bitmap.width / 1400)));
  empty.hidden = true;
  wrap.hidden = false;
  fit();
  render();
  dimensions.textContent = `${bitmap.width} × ${bitmap.height}`;
  setStatus("Loaded");
}

// ---------- wiring ----------

toolButtons.forEach((button) => {
  button.addEventListener("click", () => setTool(button.dataset.tool as Tool));
});
$("more").addEventListener("click", () => {
  const all = tools.classList.contains("compact");
  if (!all && tools.querySelector(".active[data-extra]")) {
    setStatus("Pick another tool first. The one in use stays on show.");
    return;
  }
  showAllTools(all);
});
document.querySelectorAll<HTMLButtonElement>(".swatch").forEach((button) => {
  button.addEventListener("click", () => setColor(button.dataset.color ?? color));
});
customColor.addEventListener("input", () => setColor(customColor.value));
widthInput.addEventListener("input", () => {
  strokeWidth = Number(widthInput.value);
  rememberPrefs();
  positionText();
});
$("undo").addEventListener("click", undo);
$("redo").addEventListener("click", redo);
$("clear").addEventListener("click", () => {
  finishText();
  if (shapes.length === 0) return;
  snapshot();
  shapes = [];
  changed();
  setStatus("Annotations cleared");
});
for (const action of outputs) {
  $(action).addEventListener("click", () => void doExport(action));
}
async function closeUnlessBusy(keep: boolean): Promise<void> {
  if (busy) return;
  busy = true;
  updateActions();
  try {
    await closeDraft(keep);
  } finally {
    busy = false;
    updateActions();
  }
}
$("keep").addEventListener("click", () => void closeUnlessBusy(true));
$("new-capture").addEventListener("click", () => void startCapture());

/** Return belongs to the button or field that has the focus. */
function onControl(event: KeyboardEvent): boolean {
  return event.target instanceof Element
    && event.target.closest("button, input, select, textarea, a, summary") !== null;
}

window.addEventListener("keydown", (event) => {
  if (event.target === textInput) return;
  const mod = event.metaKey || event.ctrlKey;
  const key = event.key.toLowerCase();
  if (mod && key === "z") {
    event.preventDefault();
    if (event.shiftKey) redo();
    else undo();
  } else if (mod && key === "y") {
    event.preventDefault();
    redo();
  } else if (mod && key === "c") {
    event.preventDefault();
    if (!event.repeat) void doExport("copy");
  } else if (mod && key === "s") {
    event.preventDefault();
    if (!event.repeat) void doExport(event.shiftKey ? "save-as" : "save");
  } else if (mod && key === "n") {
    event.preventDefault();
    void startCapture();
  } else if (event.key === "Escape") {
    cancelDraft();
  } else if (draft?.pointerId === KEYBOARD && "x1" in draft.shape && ARROWS[event.key]) {
    event.preventDefault();
    nudge(draft.shape, ARROWS[event.key]!, event);
  } else if (event.key === "Enter" && !mod && !onControl(event)) {
    event.preventDefault();
    if (event.repeat) return;
    if (draft?.pointerId === KEYBOARD && "x1" in draft.shape) {
      const finished = draft.shape;
      draft = null;
      finishBox(finished);
    } else {
      placeMark();
    }
  } else if (!mod && !event.altKey) {
    const next = TOOL_KEYS[key];
    if (next) {
      event.preventDefault();
      setTool(next);
    }
  }
});

window.addEventListener("resize", fit);
watchDisplayScale();
window.addEventListener("dragover", (event) => event.preventDefault());
window.addEventListener("drop", (event) => {
  // Only reaches here outside Tauri (a plain browser during development);
  // inside the app the window's native drag-drop handler opens the file.
  event.preventDefault();
  const file = event.dataTransfer?.files[0];
  if (!file || !file.type.startsWith("image/")) return;
  void createImageBitmap(file).then((next) => {
    ++loadVersion;
    captureId = null;
    bitmap?.close();
    bitmap = next;
    resetForBitmap();
  });
});
window.addEventListener("contextmenu", (event) => event.preventDefault());

// ---------- settings panel ----------

const panel = $<HTMLElement>("settings");
const form = $<HTMLFormElement>("settings-form");
const settingsError = $<HTMLParagraphElement>("settings-error");

function field<T extends HTMLElement>(name: string): T {
  const element = form.elements.namedItem(name);
  if (!element) throw new Error(`missing settings field ${name}`);
  return element as T;
}

function openSettings(): void {
  finishText();
  const current = settings;
  if (!current) {
    setStatus("Settings are unavailable outside the app");
    return;
  }
  field<HTMLSelectElement>("after_capture").value = current.after_capture;
  field<HTMLInputElement>("close_on_copy").checked = current.close_on_copy;
  field<HTMLInputElement>("close_on_save").checked = current.close_on_save;
  field<HTMLInputElement>("save_dir").value = current.save_dir ?? "";
  field<HTMLInputElement>("file_pattern").value = current.file_pattern;
  field<HTMLInputElement>("shortcut").value = current.shortcut;
  field<HTMLInputElement>("launch_at_login").checked = current.launch_at_login;
  field<HTMLInputElement>("notify").checked = current.notify;
  field<HTMLSelectElement>("dock_icon").value = current.dock_icon;
  field<HTMLInputElement>("check_updates").checked = current.check_updates;
  const mac = navigator.platform.toLowerCase().includes("mac");
  $("dock-row").hidden = !mac;
  for (const element of toolkitFields.querySelectorAll<HTMLElement>("[data-mac]")) element.hidden = !mac;
  void openToolkit();
  void updatePatternPreview();
  settingsError.hidden = true;
  panel.hidden = false;
  field<HTMLSelectElement>("after_capture").focus();
}

function closeSettings(): void {
  panel.hidden = true;
}

/** Settings for the shelf. Disabled until they are read, so blanks never replace them. */
const toolkitFields = $<HTMLFieldSetElement>("toolkit");
const skipField = field<HTMLTextAreaElement>("clipboard_skip");
const skipLines = () => skipField.value.split("\n").map((app) => app.trim()).filter(Boolean);
let skipAsOpened: string[] = [];

async function openToolkit(): Promise<void> {
  toolkitFields.disabled = true;
  try {
    const current = await getToolkit();
    field<HTMLInputElement>("shelf_shortcut").value = current.shelf_shortcut ?? "";
    field<HTMLInputElement>("island").checked = current.island;
    field<HTMLInputElement>("clipboard").checked = current.clipboard;
    skipField.value = current.clipboard_skip.join("\n");
    skipAsOpened = current.clipboard_skip;
    toolkitFields.disabled = false;
  } catch (error) {
    console.error(error);
  }
}

/** Whether there was something to save. */
async function saveToolkit(): Promise<boolean> {
  if (toolkitFields.disabled) return false;
  const shortcut = field<HTMLInputElement>("shelf_shortcut").value.trim();
  const skip = skipLines();
  // Read again: the shelf may have paused the history or listed another app
  // since the panel opened.
  const current = await getToolkit();
  const listed = current.clipboard_skip.filter((app) => !skipAsOpened.includes(app));
  await setToolkit({
    ...current,
    shelf_shortcut: shortcut === "" ? null : shortcut,
    island: field<HTMLInputElement>("island").checked,
    clipboard: field<HTMLInputElement>("clipboard").checked,
    clipboard_skip: [...skip, ...listed],
  });
  skipAsOpened = skip;
  return true;
}

function readForm(): Settings {
  const base = settings ?? {
    after_capture: "edit",
    close_on_copy: true,
    close_on_save: false,
    save_dir: null,
    file_pattern: "capture-%datetime%",
    shortcut: "CmdOrCtrl+Shift+2",
    launch_at_login: false,
    notify: true,
    dock_icon: "never",
    check_updates: true,
    skip_move_prompt: false,
    editor: { tool, color, width: strokeWidth },
  };
  const dir = field<HTMLInputElement>("save_dir").value.trim();
  return {
    ...base,
    after_capture: field<HTMLSelectElement>("after_capture").value as Settings["after_capture"],
    close_on_copy: field<HTMLInputElement>("close_on_copy").checked,
    close_on_save: field<HTMLInputElement>("close_on_save").checked,
    save_dir: dir === "" ? null : dir,
    file_pattern: field<HTMLInputElement>("file_pattern").value.trim(),
    shortcut: field<HTMLInputElement>("shortcut").value.trim(),
    launch_at_login: field<HTMLInputElement>("launch_at_login").checked,
    notify: field<HTMLInputElement>("notify").checked,
    dock_icon: field<HTMLSelectElement>("dock_icon").value as Settings["dock_icon"],
    check_updates: field<HTMLInputElement>("check_updates").checked,
    editor: { tool, color, width: strokeWidth },
  };
}

const patternPreview = $<HTMLParagraphElement>("pattern-preview");
let previewTimer: number | undefined;

async function updatePatternPreview(): Promise<void> {
  const pattern = field<HTMLInputElement>("file_pattern").value.trim();
  try {
    const path = await previewFileName(pattern);
    patternPreview.textContent = `Example: ${path}`;
    patternPreview.classList.remove("invalid");
  } catch (error) {
    patternPreview.textContent = String(error);
    patternPreview.classList.add("invalid");
  }
}

field<HTMLInputElement>("file_pattern").addEventListener("input", () => {
  window.clearTimeout(previewTimer);
  previewTimer = window.setTimeout(() => void updatePatternPreview(), 150);
});

async function fillTokenList(): Promise<void> {
  const list = $<HTMLDListElement>("token-list");
  list.replaceChildren();
  for (const [token, help] of await namingTokens()) {
    const dt = document.createElement("dt");
    dt.textContent = token;
    const dd = document.createElement("dd");
    dd.textContent = help;
    list.append(dt, dd);
  }
}

form.addEventListener("submit", (event) => {
  event.preventDefault();
  void (async () => {
    const problems: string[] = [];
    try {
      settings = await setSettings(readForm());
      applyShortcutHint((await appInfo()).shortcut);
    } catch (error) {
      problems.push(String(error));
    }
    // Also when the others were refused: turning clipboard history off must
    // not wait for a shortcut or a folder that does not work.
    try {
      if (await saveToolkit() && problems.length > 0) {
        problems.push("The shelf and clipboard settings are saved.");
      }
    } catch (error) {
      problems.push(String(error));
    }
    if (problems.length > 0) {
      settingsError.textContent = problems.join(". ");
      settingsError.hidden = false;
      return;
    }
    closeSettings();
    setStatus("Settings saved");
  })();
});
$("settings-cancel").addEventListener("click", closeSettings);
$("open-settings").addEventListener("click", () => (panel.hidden ? openSettings() : closeSettings()));
$("pick-dir").addEventListener("click", () => {
  void pickSaveDir().then((dir) => {
    if (dir) field<HTMLInputElement>("save_dir").value = dir;
  });
});
$("reset-dir").addEventListener("click", () => {
  field<HTMLInputElement>("save_dir").value = "";
});
form.addEventListener("keydown", (event) => {
  // Keep tool shortcuts and Escape-to-cancel-draft out of the form.
  event.stopPropagation();
  if (event.key === "Escape") closeSettings();
});

function applyShortcutHint(shortcut: string | null): void {
  const mac = navigator.platform.toLowerCase().includes("mac");
  $("with-shortcut").hidden = shortcut === null;
  $("without-shortcut").hidden = shortcut !== null;
  $("shortcut").textContent = (mac
    ? shortcut?.replace("CmdOrCtrl", "⌘").replace("Shift", "⇧").replace(/\+/g, "")
    : shortcut?.replace("CmdOrCtrl", "Ctrl")) ?? "";
  if (mac) $("tray-name").textContent = "menu bar icon";
}

async function main(): Promise<void> {
  updateActions();
  let initialTool: Tool = "arrow";
  let initialColor = "#ff3b30";
  try {
    settings = await getSettings();
    const prefs = settings.editor;
    if (prefs.tool in TOOL_KEYS || Object.values(TOOL_KEYS).includes(prefs.tool as Tool)) {
      initialTool = prefs.tool as Tool;
    }
    if (/^#[0-9a-f]{6}$/i.test(prefs.color)) initialColor = prefs.color;
    strokeWidth = Math.min(12, Math.max(1, prefs.width));
    widthInput.value = String(strokeWidth);
    const info = await appInfo();
    applyShortcutHint(info.shortcut);
    $("shortcut-hint").hidden = info.wayland_command !== null;
    $("wayland-hint").hidden = info.wayland_command === null;
    $("wayland-command").textContent = info.wayland_command;
    $("settings-path").textContent = `Stored at ${info.settings_path}`;
    field<HTMLInputElement>("save_dir").placeholder = info.default_save_dir;
    await fillTokenList();
  } catch {
    // Outside Tauri (plain-browser development) there are no settings.
  }
  setTool(initialTool);
  setColor(initialColor);
  try {
    await onEditorClose(() => closeUnlessBusy(false));
    await listen("capture-new", load);
    await listen("open-settings", () => openSettings());
  } catch {
    // Outside Tauri there is no event bridge.
  }
  await load();
}

void main();

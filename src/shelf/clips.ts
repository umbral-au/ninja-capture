// Clipboard history on the shelf's page. There is no sign of it until it is
// turned on in Settings. It copies back and never pastes.

import { listen } from "@tauri-apps/api/event";
import {
  clipsClear,
  clipsCopy,
  clipsExclude,
  clipsList,
  clipsPause,
  clipsPin,
  clipsRemove,
  shelfClose,
  type ClipLine,
  type Clips,
  type ClipSkip,
} from "../shared/ipc";
import { busy, leavesIn, plural, run, status, text, timeOf } from "./page";

type Action = "copy" | "pin" | "remove" | "exclude";

const get = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const views = get("views");
const tabs = [get<HTMLButtonElement>("show-captures"), get<HTMLButtonElement>("show-clips")];
const panels = [get("captures"), get("clips")];
const list = get<HTMLUListElement>("clip-list");
const pause = get<HTMLButtonElement>("pause");
const clear = get<HTMLButtonElement>("clear-clips");

const SKIPPED: Record<Exclude<ClipSkip, "blocked">, string> = {
  private: "was marked private by its app",
  remote: "came from another device",
  app: "may have come from an app on your list",
  "not-text": "was not text",
  "too-long": "was longer than 20,000 characters",
  secret: "looked like a password, key, code or card number",
};

let clips: Clips = { state: "off", skipped: 0, last: null, lines: [] };
let confirming = false;

function view(at: number): void {
  tabs.forEach((tab, index) => {
    tab.setAttribute("aria-selected", String(index === at));
    tab.tabIndex = index === at ? 0 : -1;
    panels[index]!.hidden = index !== at;
  });
}

function explain(): string {
  if (clips.state === "paused") return "Paused. Nothing you copy is read until you resume.";
  if (clips.last === "blocked") {
    return "macOS does not let Axio Capture read the clipboard. You can allow it in System Settings, "
      + "under Privacy & Security.";
  }
  if (clips.last === null) return "Text you copy in any app is kept here for up to 8 hours.";
  return `${plural(clips.skipped, "copy", "copies")} not kept. The last one ${SKIPPED[clips.last]}.`;
}

function button(line: ClipLine, action: Action, label: string, keys?: string): HTMLButtonElement {
  const element = text("button", label);
  element.dataset.clip = action;
  if (keys) element.setAttribute("aria-keyshortcuts", keys);
  element.addEventListener("click", () => act(line, action));
  return element;
}

function describe(line: ClipLine): HTMLLIElement {
  const item = document.createElement("li");
  item.dataset.id = String(line.id);
  const words = text("p", line.more > 0 ? `${line.text}…` : line.text);
  words.className = "words";
  const about = text("p", [
    line.app,
    timeOf(line.copied),
    line.leaves === null ? "Pinned" : leavesIn(line.leaves),
    line.more > 0 ? `${line.more.toLocaleString("en")} more characters` : null,
  ].filter(Boolean).join(" · "));
  about.className = "origin";

  const copy = button(line, "copy", "Copy", "Meta+C Control+C");
  copy.className = "primary";
  const pin = button(line, "pin", "Pin", "P");
  pin.setAttribute("aria-pressed", String(line.pinned));
  const actions = document.createElement("div");
  actions.className = "actions";
  actions.setAttribute("role", "group");
  actions.setAttribute("aria-label", line.text.trim().slice(0, 60));
  actions.append(copy, pin, button(line, "remove", "Remove", "Delete"));
  if (line.app) actions.append(button(line, "exclude", `Never keep from ${line.app}`));
  item.append(words, about, actions);
  return item;
}

function find(id: number, action: Action): HTMLButtonElement | null {
  return list.querySelector(`li[data-id="${id}"] [data-clip="${action}"]`);
}

function focused(): { id: number; action: Action } | null {
  const element = document.activeElement?.closest<HTMLElement>("[data-clip]");
  const item = element?.closest("li");
  return element && item ? { id: Number(item.dataset.id), action: element.dataset.clip as Action } : null;
}

function render(before: ClipLine[]): void {
  const off = clips.state === "off";
  views.hidden = off;
  if (off) view(0);
  const chosen = focused();
  list.replaceChildren(...clips.lines.map(describe));
  get("clips-empty").hidden = clips.lines.length > 0;
  get("clips-state").textContent = explain();
  pause.textContent = clips.state === "paused" ? "Resume" : "Pause";
  const onlyPins = clips.lines.length > 0 && clips.lines.every((line) => line.pinned);
  if (!onlyPins) confirming = false;
  clear.textContent = onlyPins ? (confirming ? "Clear pins for good" : "Clear pins") : "Clear";
  clear.disabled = clips.lines.length === 0;
  if (!chosen) return;
  // The same clip, or else the nearest one that is still there.
  const at = before.findIndex((line) => line.id === chosen.id);
  const near = [...before.slice(at), ...before.slice(0, at).reverse()]
    .find((line) => clips.lines.some((next) => next.id === line.id));
  if (near) find(near.id, near.id === chosen.id ? chosen.action : "copy")?.focus();
  else pause.focus();
}

function act(line: ClipLine, action: Action): void {
  switch (action) {
    case "copy":
      void run(async () => {
        if (await clipsCopy(line.id)) await shelfClose();
        return "Copied. Paste it where you need it.";
      });
      break;
    case "pin":
      void run(async () => {
        await clipsPin(line.id);
        return line.pinned ? "Unpinned" : "Pinned. It stays until you remove it or quit.";
      });
      break;
    case "remove":
      void run(async () => {
        await clipsRemove(line.id);
        return "Removed";
      });
      break;
    case "exclude":
      void run(async () => `Nothing from ${await clipsExclude(line.id)} is kept from now on, `
        + "and what was kept is gone. Settings has the list.");
  }
}

tabs.forEach((tab, at) => tab.addEventListener("click", () => view(at)));
views.addEventListener("keydown", (event) => {
  if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
  event.preventDefault();
  const other = panels[0]!.hidden ? 0 : 1;
  view(other);
  tabs[other]!.focus();
});
pause.addEventListener("click", () => void run(async () => {
  const paused = clips.state !== "paused";
  await clipsPause(paused);
  return paused ? "Paused" : "History starts again with the next thing you copy.";
}));
clear.addEventListener("click", () => {
  if (busy) return;
  const pins = clips.lines.every((line) => line.pinned);
  if (pins && !confirming) {
    confirming = true;
    clear.textContent = "Clear pins for good";
    status.textContent = "Only pinned clips are left. Press again to delete them too.";
    return;
  }
  confirming = false;
  void run(async () => {
    await clipsClear(pins);
    return pins ? "History deleted, pins included." : "History deleted. Pins are still here.";
  });
});
clear.addEventListener("blur", () => {
  if (!confirming) return;
  confirming = false;
  clear.textContent = "Clear pins";
});

document.addEventListener("keydown", (event) => {
  if (panels[1]!.hidden) return;
  const key = event.key.toLowerCase();
  const chosen = focused();
  const at = clips.lines.findIndex((line) => line.id === chosen?.id);
  if (key === "arrowdown" || key === "arrowup") {
    event.preventDefault();
    const next = chosen ? at + (key === "arrowdown" ? 1 : -1) : 0;
    const line = clips.lines[Math.min(Math.max(next, 0), clips.lines.length - 1)];
    if (line) find(line.id, "copy")?.focus();
    return;
  }
  const line = clips.lines[at];
  if (!line || event.repeat) return;
  const mod = event.metaKey || event.ctrlKey;
  const action = mod ? (key === "c" ? "copy" : null)
    : key === "p" ? "pin" : key === "delete" || key === "backspace" ? "remove" : null;
  if (!action) return;
  event.preventDefault();
  act(line, action);
});

let loading = 0;

async function load(): Promise<void> {
  const version = ++loading;
  const next = await clipsList();
  if (version !== loading) return;
  const before = clips.lines;
  clips = next;
  render(before);
}

export async function start(): Promise<void> {
  try {
    await listen("clips-changed", load);
  } catch {
    // Outside Tauri there is no event bridge.
  }
  try {
    await load();
  } catch (error) {
    console.error(error);
  }
}

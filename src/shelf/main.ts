// The shelf: finished pictures to copy, save or open again. It never sees an
// original or the marks, only what Rust says about them.

import { listen } from "@tauri-apps/api/event";
import {
  shelfClear,
  shelfClose,
  shelfCopy,
  shelfEdit,
  shelfList,
  shelfPin,
  shelfRemove,
  shelfSave,
  shelfThumbnail,
  startCapture,
  type Card,
} from "../shared/ipc";

type Action = "copy" | "save" | "edit" | "pin" | "remove";

const list = document.getElementById("cards") as HTMLUListElement;
const empty = document.getElementById("empty") as HTMLParagraphElement;
const status = document.getElementById("status") as HTMLParagraphElement;
const capture = document.getElementById("capture") as HTMLButtonElement;
const clear = document.getElementById("clear") as HTMLButtonElement;

let cards: Card[] = [];
/** Thumbnail addresses by capture, with the revision they show. */
const pictures = new Map<number, { revision: number; url: string }>();
/** What a second press removes for good. */
let confirming: number | "all" | null = null;
let busy = false;

const plural = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`;
const atRisk = (card: Card) => !card.used || card.pinned;

function stays(card: Card): string {
  if (card.open) return "Open in the editor";
  if (card.pinned) return "Pinned";
  if (!card.used) return "Not copied or saved yet";
  if (card.leaves === null) return "";
  const minutes = Math.max(1, Math.round((card.leaves - Date.now()) / 60_000));
  return `Leaves in ${minutes >= 60 ? `${Math.round(minutes / 60)} h` : `${minutes} min`}`;
}

function contents(card: Card): string {
  if (card.marks === 0) return "As captured, nothing covered";
  const marks = plural(card.marks, "mark", "marks");
  if (card.covers === 0) return `${marks}, nothing covered`;
  if (card.covers === card.marks) return plural(card.covers, "cover", "covers");
  return `${marks}, ${card.covers === 1 ? "1 of them a cover" : `${card.covers} of them covers`}`;
}

function text<K extends keyof HTMLElementTagNameMap>(tag: K, words: string): HTMLElementTagNameMap[K] {
  const element = document.createElement(tag);
  element.textContent = words;
  return element;
}

function button(card: Card, action: Action, label: string, keys: string): HTMLButtonElement {
  const element = text("button", label);
  element.dataset.action = action;
  element.setAttribute("aria-keyshortcuts", keys);
  element.addEventListener("click", () => act(card.id, action));
  return element;
}

function nameOf(card: Card): string {
  const time = new Date(card.taken).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  return `Capture at ${time}`;
}

function pictureOf(card: Card): HTMLDivElement {
  const picture = document.createElement("div");
  picture.className = "picture";
  const known = pictures.get(card.id);
  if (!card.ready) {
    picture.append(text("p", "Open it to finish its marks"));
  } else if (known) {
    const image = document.createElement("img");
    image.src = known.url;
    image.alt = `${nameOf(card)}, ${contents(card)}`;
    picture.append(image);
  }
  return picture;
}

function describe(card: Card): HTMLLIElement {
  const item = document.createElement("li");
  item.dataset.id = String(card.id);
  const name = nameOf(card);

  const about = document.createElement("div");
  about.className = "about";
  about.append(
    text("h2", name),
    text("p", `${card.width} × ${card.height} · ${contents(card)}`),
    text("p", stays(card)),
  );

  const copy = button(card, "copy", "Copy", "Meta+C Control+C");
  copy.className = "primary";
  copy.disabled = !card.ready;
  const save = button(card, "save", "Save", "S");
  save.disabled = !card.ready;
  const edit = button(card, "edit", "Edit", "E");
  const pin = button(card, "pin", "Pin", "P");
  pin.setAttribute("aria-pressed", String(card.pinned));
  const remove = button(card, "remove", confirming === card.id ? "Remove for good" : "Remove", "Delete");
  remove.disabled = card.open;
  const actions = document.createElement("div");
  actions.className = "actions";
  actions.setAttribute("role", "group");
  actions.setAttribute("aria-label", name);
  actions.append(copy, save, edit, pin, remove);

  item.append(pictureOf(card), about, actions);
  return item;
}

function find(id: number, action: Action): HTMLButtonElement | null {
  return list.querySelector(`li[data-id="${id}"] [data-action="${action}"]`);
}

/** The first thing to press: Copy, or Edit while there is nothing to copy. */
function primary(item: Element | null | undefined): HTMLButtonElement | null {
  return item?.querySelector<HTMLButtonElement>("button:enabled") ?? null;
}

function focused(): { at: number; id: number; action: Action } | null {
  const element = document.activeElement?.closest<HTMLElement>("[data-action]");
  const item = element?.closest("li");
  if (!element || !item) return null;
  return {
    at: [...list.children].indexOf(item),
    id: Number(item.dataset.id),
    action: element.dataset.action as Action,
  };
}

function render(): void {
  const before = focused();
  list.replaceChildren(...cards.map(describe));
  empty.hidden = cards.length > 0;
  clear.disabled = cards.every((card) => card.open);
  clear.textContent = confirming === "all" ? "Clear for good" : "Clear";
  // Clear turns itself off, and a disabled button holds no focus.
  const elsewhere = document.activeElement?.matches("button:enabled") ?? false;
  if (!before && elsewhere) return;
  const same = before && find(before.id, before.action);
  const next = same && !same.disabled
    ? same
    : primary(list.children[Math.min(before?.at ?? 0, cards.length - 1)]);
  (next ?? capture).focus();
}

function stopConfirming(): void {
  if (confirming === null) return;
  const id = confirming;
  confirming = null;
  if (id === "all") clear.textContent = "Clear";
  else find(id, "remove")?.replaceChildren("Remove");
}

/** Whether to go ahead; the first press only asks. */
function confirmed(what: number | "all", question: string): boolean {
  if (confirming === what) {
    confirming = null;
    return true;
  }
  stopConfirming();
  confirming = what;
  status.textContent = question;
  if (what === "all") clear.textContent = "Clear for good";
  else find(what, "remove")?.replaceChildren("Remove for good");
  return false;
}

/** One thing at a time, so a second press cannot copy twice. */
async function run(work: () => Promise<string>): Promise<void> {
  if (busy) return;
  busy = true;
  try {
    status.textContent = await work();
  } catch (error) {
    status.textContent = String(error);
  } finally {
    busy = false;
  }
}

function act(id: number, action: Action): void {
  const card = cards.find((card) => card.id === id);
  if (!card || busy || find(id, action)?.disabled) return;
  if (action !== "remove") stopConfirming();
  switch (action) {
    case "copy":
      void run(async () => {
        if (await shelfCopy(id)) await shelfClose();
        return "Copied. Paste it where you need it.";
      });
      break;
    case "save":
      void run(async () => `Saved to ${await shelfSave(id)}`);
      break;
    case "edit":
      void run(async () => {
        await shelfEdit(id);
        return "";
      });
      break;
    case "pin":
      void run(async () => {
        await shelfPin(id);
        return card.pinned ? "Unpinned" : "Pinned. It stays until you remove it or quit.";
      });
      break;
    case "remove":
      if (atRisk(card) && !confirmed(id, card.used
        ? "This capture is pinned. Press again to remove it for good."
        : "This capture has not been copied or saved. Press again to remove it for good.")) return;
      void run(async () => {
        await shelfRemove(id);
        return "Removed";
      });
  }
}

clear.addEventListener("click", () => {
  const lost = cards.filter((card) => atRisk(card) && !card.open).length;
  if (busy) return;
  if (lost > 0 && !confirmed("all", `${plural(lost, "capture is", "captures are")} pinned or not `
    + "copied or saved yet. Press again to clear the shelf for good.")) return;
  void run(async () => {
    await shelfClear();
    return "Shelf cleared";
  });
});
capture.addEventListener("click", () => void startCapture());

document.addEventListener("focusin", (event) => {
  const what = confirming === "all" ? clear : confirming !== null && find(confirming, "remove");
  if (what && event.target !== what) stopConfirming();
});

const LETTERS: Record<string, Action> = {
  s: "save", e: "edit", p: "pin", delete: "remove", backspace: "remove",
};

document.addEventListener("keydown", (event) => {
  const key = event.key.toLowerCase();
  if (key === "escape") {
    event.preventDefault();
    void shelfClose();
    return;
  }
  const at = focused();
  if (key === "arrowdown" || key === "arrowup") {
    event.preventDefault();
    const next = at ? at.at + (key === "arrowdown" ? 1 : -1) : 0;
    primary(list.children[Math.min(Math.max(next, 0), cards.length - 1)])?.focus();
    return;
  }
  if (!at || event.repeat) return;
  const mod = event.metaKey || event.ctrlKey;
  const action = mod ? (key === "c" ? "copy" : undefined) : LETTERS[key];
  if (!action) return;
  event.preventDefault();
  if (action === "remove") {
    // Moving there first keeps the question up until something else is chosen.
    find(at.id, "remove")?.focus();
  }
  act(at.id, action);
});
document.addEventListener("contextmenu", (event) => event.preventDefault());

let loading = 0;

async function load(): Promise<void> {
  const version = ++loading;
  let next;
  try {
    next = await shelfList();
  } catch (error) {
    status.textContent = String(error);
    return;
  }
  if (version !== loading) return;
  cards = next;
  for (const [id, picture] of pictures) {
    const card = cards.find((card) => card.id === id);
    if (card?.ready && card.revision === picture.revision) continue;
    URL.revokeObjectURL(picture.url);
    pictures.delete(id);
  }
  if (typeof confirming === "number" && !cards.some((card) => card.id === confirming)) confirming = null;
  render();
  await Promise.all(cards.filter((card) => card.ready && !pictures.has(card.id)).map(async (card) => {
    try {
      const url = URL.createObjectURL(await shelfThumbnail(card.id));
      if (version !== loading) {
        URL.revokeObjectURL(url);
        return;
      }
      pictures.set(card.id, { revision: card.revision, url });
      // Only the picture, so the button in focus keeps it.
      list.querySelector(`li[data-id="${card.id}"] .picture`)?.replaceWith(pictureOf(card));
    } catch (error) {
      console.error(error);
    }
  }));
}

async function main(): Promise<void> {
  try {
    await listen("shelf-changed", load);
  } catch {
    // Outside Tauri there is no event bridge.
  }
  await load();
}

void main();

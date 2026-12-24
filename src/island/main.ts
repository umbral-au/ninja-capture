// The island: how many captures the shelf holds, and one click to open it.

import { listen } from "@tauri-apps/api/event";
import { islandCounts, islandOpen } from "../shared/ipc";

const button = document.querySelector("button") as HTMLButtonElement;
let loading = 0;

async function load(): Promise<void> {
  const version = ++loading;
  const { captures, waiting } = await islandCounts();
  if (version !== loading) return;
  button.textContent = captures === 0 ? "Shelf" : `Shelf ${captures}`;
  button.dataset.waiting = String(waiting > 0);
  const held = captures === 0 ? "empty" : `${captures} ${captures === 1 ? "capture" : "captures"}`;
  button.ariaLabel = `Open the shelf, ${held}${waiting > 0 ? `, ${waiting} not copied or saved` : ""}`;
}

button.addEventListener("click", () => void islandOpen());
document.addEventListener("contextmenu", (event) => event.preventDefault());

async function main(): Promise<void> {
  try {
    await listen("shelf-changed", load);
  } catch {
    // Outside Tauri there is no event bridge.
  }
  await load();
}

void main();

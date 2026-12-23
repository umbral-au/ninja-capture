// What the captures and the clipboard on the shelf's page share.

export const status = document.getElementById("status") as HTMLParagraphElement;

export const plural = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`;

export function text<K extends keyof HTMLElementTagNameMap>(tag: K, words: string): HTMLElementTagNameMap[K] {
  const element = document.createElement(tag);
  element.textContent = words;
  return element;
}

export const timeOf = (at: number) =>
  new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

export function leavesIn(at: number): string {
  const minutes = Math.max(1, Math.round((at - Date.now()) / 60_000));
  return `Leaves in ${minutes >= 60 ? `${Math.round(minutes / 60)} h` : `${minutes} min`}`;
}

export let busy = false;

/** One thing at a time, so a second press cannot copy twice. */
export async function run(work: () => Promise<string>): Promise<void> {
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

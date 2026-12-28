/**
 * “选择文件或目录”: one entry point per kind. Directories use the File
 * System Access API when the browser has it and fall back to a
 * webkitdirectory input otherwise; files always use a multi-file input.
 */

export type PickResult =
  | { kind: "handle"; handle: FileSystemDirectoryHandle }
  | { kind: "files"; files: File[] };

declare global {
  interface Window {
    showDirectoryPicker?: (options?: { mode?: "read" | "readwrite" }) => Promise<FileSystemDirectoryHandle>;
  }
}

export async function pickFiles(): Promise<PickResult | null> {
  const files = await openInput(false);
  return files && files.length > 0 ? { kind: "files", files } : null;
}

export async function pickDirectory(): Promise<PickResult | null> {
  if (typeof window !== "undefined" && typeof window.showDirectoryPicker === "function") {
    try {
      const handle = await window.showDirectoryPicker({ mode: "read" });
      return { kind: "handle", handle };
    } catch (err) {
      if (isAbort(err)) return null;
      // SecurityError and friends: fall through to the input fallback.
    }
  }
  const files = await openInput(true);
  return files && files.length > 0 ? { kind: "files", files } : null;
}

/** “从本地新增”: one or more tokenizer.json files. */
export async function pickTokenizerFiles(): Promise<File[] | null> {
  return openInput(false, ".json,application/json");
}

function isAbort(err: unknown): boolean {
  return err instanceof DOMException && err.name === "AbortError";
}

/** Resolves with the chosen files, or null when the dialog was dismissed. */
function openInput(directory: boolean, accept = ""): Promise<File[] | null> {
  return new Promise((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.multiple = true;
    if (accept) input.accept = accept;
    if (directory) input.setAttribute("webkitdirectory", "");
    input.style.display = "none";
    let settled = false;
    const finish = (files: File[] | null): void => {
      if (settled) return;
      settled = true;
      input.remove();
      resolve(files);
    };
    input.addEventListener("change", () => finish(input.files ? Array.from(input.files) : null));
    input.addEventListener("cancel", () => finish(null));
    document.body.appendChild(input);
    input.click();
  });
}

import { readFileSync } from "node:fs";

export function readSnapshot(path: string): Buffer | null {
  try {
    return readFileSync(path);
  } catch (err) {
    if ((err as NodeJS.ErrnoException).code === "ENOENT") {
      return null;
    }
    throw err;
  }
}

export function restore(path: string, sink: (data: Buffer) => void): boolean {
  const data = readSnapshot(path);
  if (data === null) {
    return false;
  }
  sink(data);
  return true;
}

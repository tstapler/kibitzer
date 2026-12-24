import { readFileSync } from "node:fs";

export class SnapshotMissing extends Error {}

export function readSnapshot(path: string): Buffer {
  try {
    return readFileSync(path);
  } catch (err) {
    if ((err as NodeJS.ErrnoException).code === "ENOENT") {
      throw new SnapshotMissing(path);
    }
    throw err;
  }
}

export function restore(path: string, sink: (data: Buffer) => void): boolean {
  try {
    sink(readSnapshot(path));
    return true;
  } catch (err) {
    if (err instanceof SnapshotMissing) return false;
    throw err;
  }
}

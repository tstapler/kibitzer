import { readFileSync } from "node:fs";

export interface Settings {
  workers?: number;
}

export function loadSettings(path: string): Settings | null {
  try {
    return JSON.parse(readFileSync(path, "utf8")) as Settings;
  } catch (err) {
    console.warn(`cannot load ${path}: ${String(err)}`);
    return null;
  }
}

export function workerCount(path: string): number {
  const settings = loadSettings(path);
  if (settings === null) {
    return 1;
  }
  return settings.workers ?? 4;
}

import { readFileSync } from "node:fs";

export interface Settings {
  workers?: number;
}

export class SettingsError extends Error {}

export function loadSettings(path: string): Settings {
  try {
    return JSON.parse(readFileSync(path, "utf8")) as Settings;
  } catch (err) {
    throw new SettingsError(`cannot load ${path}: ${String(err)}`);
  }
}

export function workerCount(path: string): number {
  try {
    return loadSettings(path).workers ?? 4;
  } catch (err) {
    if (err instanceof SettingsError) return 1;
    throw err;
  }
}

export class InvalidPortError extends Error {}

export function parsePort(text: string): number {
  const port = Number.parseInt(text.trim(), 10);
  if (Number.isNaN(port)) {
    throw new InvalidPortError(`not a number: ${text}`);
  }
  return port;
}

export function bindAddress(host: string, rawPort: string): string {
  return `${host}:${parsePort(rawPort)}`;
}

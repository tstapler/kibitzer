export function parsePort(text: string): number {
  try {
    const port = Number.parseInt(text.trim(), 10);
    if (Number.isNaN(port)) {
      throw new Error("NaN");
    }
    return port;
  } catch (err) {
    return -1;
  }
}

export function bindAddress(host: string, rawPort: string): string | undefined {
  const port = parsePort(rawPort);
  if (port === -1) {
    return undefined;
  }
  return `${host}:${port}`;
}

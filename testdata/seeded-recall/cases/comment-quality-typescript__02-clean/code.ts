/**
 * Parses `<n>ms`, `<n>s` or `<n>m` into milliseconds; throws on anything else.
 */
export function parseDuration(text: string): number {
  const match = /^(\d+)(ms|s|m)$/.exec(text.trim());
  if (!match) {
    throw new Error(`bad duration: ${text}`);
  }
  const unit = match[2] === "ms" ? 1 : match[2] === "s" ? 1000 : 60000;
  return Number(match[1]) * unit;
}

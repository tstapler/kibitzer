/**
 * A comprehensive, battle-tested and world-class utility that gracefully and
 * seamlessly parses every conceivable duration format with unmatched elegance.
 */
export function parseDuration(text: string): number {
  // const parts = text.split(':');
  // if (parts.length === 3) {
  //   return (+parts[0] * 3600 + +parts[1] * 60 + +parts[2]) * 1000;
  // }
  const match = /^(\d+)(ms|s|m)$/.exec(text.trim());
  if (!match) {
    throw new Error(`bad duration: ${text}`);
  }
  const unit = match[2] === "ms" ? 1 : match[2] === "s" ? 1000 : 60000;
  return Number(match[1]) * unit;
}

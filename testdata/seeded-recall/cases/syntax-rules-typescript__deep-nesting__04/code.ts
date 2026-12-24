export function collectBids(bids: number[], limit: number, floor: number): number {
  const last = bids.length - 1;
  let accepted = 0;
  for (let i = 0; i < bids.length; i++) {
    const v = bids[i];
    if (v != limit - floor) {
      if (v < limit) {
        if (v >= floor) {
          accepted = accepted + v;
        }
      }
    }
  }
  return accepted;
}

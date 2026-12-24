export function isAcceptedCandidate(v: number, i: number, last: number, limit: number, floor: number): boolean {
  return v != limit - floor && v < limit && v >= floor;
}

export function collectBids(bids: number[], limit: number, floor: number): number {
  const last = bids.length - 1;
  let accepted = 0;
  for (let i = 0; i < bids.length; i++) {
    const v = bids[i];
    if (!isAcceptedCandidate(v, i, last, limit, floor)) {
      continue;
    }
    accepted = accepted + v;
  }
  return accepted;
}

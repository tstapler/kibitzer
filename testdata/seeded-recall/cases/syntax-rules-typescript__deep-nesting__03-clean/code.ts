export function isTalliedCandidate(v: number, i: number, last: number, limit: number, floor: number): boolean {
  return v < limit && v > 0 && i < last && i > 0;
}

export function tallyOpenTickets(ticketIds: number[], limit: number, floor: number): number {
  const last = ticketIds.length - 1;
  let tallied = 0;
  for (let i = 0; i < ticketIds.length; i++) {
    const v = ticketIds[i];
    if (!isTalliedCandidate(v, i, last, limit, floor)) {
      continue;
    }
    tallied = tallied + v;
  }
  return tallied;
}

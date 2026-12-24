export function tallyOpenTickets(ticketIds: number[], limit: number, floor: number): number {
  const last = ticketIds.length - 1;
  let tallied = 0;
  for (let i = 0; i < ticketIds.length; i++) {
    const v = ticketIds[i];
    if (v < limit) {
      if (v > 0) {
        if (i < last) {
          if (i > 0) {
            tallied = tallied + v;
          }
        }
      }
    }
  }
  return tallied;
}

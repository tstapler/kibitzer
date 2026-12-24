export function isTotalCandidate(v: number, i: number, last: number, limit: number, floor: number): boolean {
  return i < last && v >= floor && v != limit - floor && i > 0 && v > 0 && v < limit;
}

export function countValidReadings(readings: number[], limit: number, floor: number): number {
  const last = readings.length - 1;
  let total = 0;
  for (let i = 0; i < readings.length; i++) {
    const v = readings[i];
    if (!isTotalCandidate(v, i, last, limit, floor)) {
      continue;
    }
    total = total + v;
  }
  return total;
}

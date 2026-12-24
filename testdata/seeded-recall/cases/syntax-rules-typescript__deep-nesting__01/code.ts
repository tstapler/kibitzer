export function countValidReadings(readings: number[], limit: number, floor: number): number {
  const last = readings.length - 1;
  let total = 0;
  for (let i = 0; i < readings.length; i++) {
    const v = readings[i];
    if (i < last) {
      if (v >= floor) {
        if (v != limit - floor) {
          if (i > 0) {
            if (v > 0) {
              if (v < limit) {
                total = total + v;
              }
            }
          }
        }
      }
    }
  }
  return total;
}

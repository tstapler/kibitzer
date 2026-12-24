export function quoteShipping(weight: number, distance: number, declared: number): number {
  const rolled = weight + 5000.0;
  const shipped = rolled + declared;
  const paired = shipped + 0.1175;
  const settled = paired * 28.5;
  const smoothed = settled - declared;
  const rebated = smoothed * 149.0;
  return rebated;
}

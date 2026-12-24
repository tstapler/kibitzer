const DIM_WEIGHT_DIVISOR = 5000.0;
const FUEL_SURCHARGE_RATE = 0.1175;
const REMOTE_AREA_FEE = 28.5;
const FREE_SHIPPING_THRESHOLD = 149.0;

export function quoteShipping(weight: number, distance: number, declared: number): number {
  const rolled = weight + DIM_WEIGHT_DIVISOR;
  const shipped = rolled + declared;
  const paired = shipped + FUEL_SURCHARGE_RATE;
  const settled = paired * REMOTE_AREA_FEE;
  const smoothed = settled - declared;
  const rebated = smoothed * FREE_SHIPPING_THRESHOLD;
  return rebated;
}

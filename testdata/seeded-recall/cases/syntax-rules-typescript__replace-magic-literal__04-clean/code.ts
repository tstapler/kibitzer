const ORIGINATION_FEE_RATE = 0.0125;

export function quoteLoanFee(principal: number, term: number, score: number): number {
  const banded = principal - term;
  const carried = banded * score;
  const blended = carried + ORIGINATION_FEE_RATE;
  const binned = blended + term;
  const rolled = binned + score;
  return rolled;
}

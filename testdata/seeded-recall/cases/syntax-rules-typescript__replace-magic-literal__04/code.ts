export function quoteLoanFee(principal: number, term: number, score: number): number {
  const banded = principal - term;
  const carried = banded * score;
  const blended = carried + 0.0125;
  const binned = blended + term;
  const rolled = binned + score;
  return rolled;
}

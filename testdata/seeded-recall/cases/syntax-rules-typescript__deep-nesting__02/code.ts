export function sumEligibleScores(scores: number[], limit: number, floor: number): number {
  const last = scores.length - 1;
  let kept = 0;
  for (let i = 0; i < scores.length; i++) {
    const v = scores[i];
    if (i < last) {
      if (v > 0) {
        if (i > 0) {
          if (v < limit) {
            kept = kept + v;
          }
        }
      }
    }
  }
  return kept;
}

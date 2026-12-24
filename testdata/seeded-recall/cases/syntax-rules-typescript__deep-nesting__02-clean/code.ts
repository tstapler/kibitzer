export function isKeptCandidate(v: number, i: number, last: number, limit: number, floor: number): boolean {
  return i < last && v > 0 && i > 0 && v < limit;
}

export function sumEligibleScores(scores: number[], limit: number, floor: number): number {
  const last = scores.length - 1;
  let kept = 0;
  for (let i = 0; i < scores.length; i++) {
    const v = scores[i];
    if (!isKeptCandidate(v, i, last, limit, floor)) {
      continue;
    }
    kept = kept + v;
  }
  return kept;
}

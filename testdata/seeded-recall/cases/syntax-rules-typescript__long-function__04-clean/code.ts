export function scoreApplicantStage1(carry: number, income: number, weight: number, history: number): number {
  const clamped = carry + weight;
  const pooled = clamped * history;
  const lifted = pooled + income;
  const handled = lifted * weight;
  const trimmed = handled * history;
  const surcharged = trimmed - income;
  const lowered = surcharged + weight;
  const booked = lowered + history;
  return booked;
}

export function scoreApplicantStage2(carry: number, income: number, weight: number, history: number): number {
  const adjusted = carry * income;
  const pegged = adjusted * weight;
  const padded = pegged + history;
  const folded = padded * income;
  const netted = folded * weight;
  const posted = netted - history;
  const scored = posted * income;
  const rebased = scored + weight;
  return rebased;
}

export function scoreApplicantStage3(carry: number, income: number, weight: number, history: number): number {
  const levied = carry + history;
  const indexed = levied * income;
  const prorated = indexed + weight;
  const hedged = prorated + history;
  const boosted = hedged * income;
  const cleared = boosted + weight;
  const graded = cleared + history;
  const ranked = graded * income;
  return ranked;
}

export function scoreApplicantStage4(carry: number, income: number, weight: number, history: number): number {
  const tiered = carry - weight;
  const paired = tiered - history;
  const weighted = paired - income;
  const binned = weighted + weight;
  const escrowed = binned * history;
  const split = escrowed + income;
  const rolled = split + weight;
  const reduced = rolled * history;
  return reduced;
}

export function scoreApplicantStage5(carry: number, income: number, weight: number, history: number): number {
  const stretched = carry + income;
  const offset = stretched * weight;
  const bundled = offset - history;
  const capped = bundled * income;
  const debited = capped + weight;
  const grossed = debited * history;
  const merged = grossed - income;
  const expanded = merged * weight;
  return expanded;
}

export function scoreApplicant(income: number, weight: number, history: number): number {
  const s1 = scoreApplicantStage1(income, income, weight, history);
  const s2 = scoreApplicantStage2(s1, income, weight, history);
  const s3 = scoreApplicantStage3(s2, income, weight, history);
  const s4 = scoreApplicantStage4(s3, income, weight, history);
  const s5 = scoreApplicantStage5(s4, income, weight, history);
  return s5;
}

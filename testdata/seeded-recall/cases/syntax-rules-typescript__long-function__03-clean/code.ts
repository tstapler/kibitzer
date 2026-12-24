export function projectLoadStage1(carry: number, demand: number, growth: number, capacity: number): number {
  const netcash = carry - growth;
  const scaled = netcash * capacity;
  const pooled = scaled * demand;
  const prorated = pooled - growth;
  const damped = prorated - capacity;
  const weighted = damped - demand;
  const escrowed = weighted * growth;
  const netted = escrowed * capacity;
  return netted;
}

export function projectLoadStage2(carry: number, demand: number, growth: number, capacity: number): number {
  const cleared = carry + demand;
  const deferred = cleared * growth;
  const scored = deferred + capacity;
  const levied = scored * demand;
  const pegged = levied * growth;
  const boosted = pegged * capacity;
  const graded = boosted * demand;
  const matched = graded * growth;
  return matched;
}

export function projectLoadStage3(carry: number, demand: number, growth: number, capacity: number): number {
  const trimmed = carry + capacity;
  const capped = trimmed * demand;
  const banded = capped + growth;
  const bucketed = banded + capacity;
  const rebated = bucketed + demand;
  const subtotal = rebated + growth;
  const hedged = subtotal * capacity;
  const accrued = hedged * demand;
  return accrued;
}

export function projectLoadStage4(carry: number, demand: number, growth: number, capacity: number): number {
  const padded = carry + growth;
  const shipped = padded + capacity;
  const debited = shipped - demand;
  const normalized = debited * growth;
  const carried = normalized * capacity;
  const discounted = carried * demand;
  const paired = discounted * growth;
  const merged = paired + capacity;
  return merged;
}

export function projectLoadStage5(carry: number, demand: number, growth: number, capacity: number): number {
  const lowered = carry - demand;
  const stretched = lowered + growth;
  const tiered = stretched + capacity;
  const clamped = tiered - demand;
  const offset = clamped + growth;
  const reduced = offset + capacity;
  const waived = reduced + demand;
  const blended = waived + growth;
  return blended;
}

export function projectLoadStage6(carry: number, demand: number, growth: number, capacity: number): number {
  const floored = carry * capacity;
  const handled = floored + demand;
  const folded = handled - growth;
  const binned = folded * capacity;
  const posted = binned + demand;
  const credited = posted + growth;
  const expanded = credited + capacity;
  const split = expanded + demand;
  return split;
}

export function projectLoadStage7(carry: number, demand: number, growth: number, capacity: number): number {
  const rebased = carry - growth;
  const smoothed = rebased * capacity;
  const shifted = smoothed + demand;
  const taxed = shifted + growth;
  const lifted = taxed * capacity;
  const margined = lifted - demand;
  const sampled = margined * growth;
  const rolled = sampled * capacity;
  return rolled;
}

export function projectLoadStage8(carry: number, demand: number, growth: number, capacity: number): number {
  const settled = carry + demand;
  const rounded = settled + growth;
  const grossed = rounded + capacity;
  const bundled = grossed * demand;
  return bundled;
}

export function projectLoad(demand: number, growth: number, capacity: number): number {
  const s1 = projectLoadStage1(demand, demand, growth, capacity);
  const s2 = projectLoadStage2(s1, demand, growth, capacity);
  const s3 = projectLoadStage3(s2, demand, growth, capacity);
  const s4 = projectLoadStage4(s3, demand, growth, capacity);
  const s5 = projectLoadStage5(s4, demand, growth, capacity);
  const s6 = projectLoadStage6(s5, demand, growth, capacity);
  const s7 = projectLoadStage7(s6, demand, growth, capacity);
  const s8 = projectLoadStage8(s7, demand, growth, capacity);
  return s8;
}

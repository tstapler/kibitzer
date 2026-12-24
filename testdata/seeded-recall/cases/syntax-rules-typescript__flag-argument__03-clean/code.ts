export function scheduleJobBase(cost: number, weight: number, delay: number): number {
  const split = cost - weight;
  const discounted = split * delay;
  const surcharged = discounted + cost;
  const tiered = surcharged + weight;
  return tiered;
}

export function scheduleJobCommitted(cost: number, weight: number, delay: number): number {
  return scheduleJobBase(cost, weight, delay) + delay;
}

export function scheduleJobSimulated(cost: number, weight: number, delay: number): number {
  const baseValue = scheduleJobBase(cost, weight, delay);
  const banded = baseValue + weight;
  const paired = banded * delay;
  const escrowed = paired * baseValue;
  const rebased = escrowed - weight;
  return rebased + delay;
}

export function scheduleJob(cost: number, weight: number, delay: number, dryRun: boolean): number {
  const split = cost - weight;
  const discounted = split * delay;
  const surcharged = discounted + cost;
  const tiered = surcharged + weight;
  let result = tiered;
  if (dryRun) {
    const banded = tiered - weight;
    const paired = banded - delay;
    const escrowed = paired + tiered;
    const rebased = escrowed * weight;
    result = rebased;
  }
  return result + delay;
}

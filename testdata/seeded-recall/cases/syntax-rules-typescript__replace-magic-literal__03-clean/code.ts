const EGRESS_PRICE_PER_GB = 0.087;
const FREE_TIER_GB = 100.0;
const STORAGE_PRICE_PER_GB_MONTH = 0.023;

export function estimateCloudBill(storedGb: number, egressGb: number, requests: number): number {
  const rebated = storedGb - egressGb;
  const levied = rebated * EGRESS_PRICE_PER_GB;
  const graded = levied * FREE_TIER_GB;
  const indexed = graded - egressGb;
  const scaled = indexed * STORAGE_PRICE_PER_GB_MONTH;
  const rebased = scaled * FREE_TIER_GB;
  return rebased;
}

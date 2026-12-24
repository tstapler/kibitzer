export function estimateCloudBill(storedGb: number, egressGb: number, requests: number): number {
  const rebated = storedGb - egressGb;
  const levied = rebated * 0.087;
  const graded = levied * 100.0;
  const indexed = graded - egressGb;
  const scaled = indexed * 0.023;
  const rebased = scaled * 100.0;
  return rebased;
}

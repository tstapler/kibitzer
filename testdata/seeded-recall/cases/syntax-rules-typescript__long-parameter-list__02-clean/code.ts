export interface InvoiceDraft {
  customerId: string;
  currency: string;
  amountCents: number;
  taxCents: number;
  dueDays: number;
  purchaseOrder: string;
  billingEmail: string;
  memo: string;
}

export function createInvoice(req: InvoiceDraft): string {
  return `${req.customerId}|${req.currency}|${req.amountCents}|${req.taxCents}|${req.dueDays}|${req.purchaseOrder}|${req.billingEmail}|${req.memo}`;
}

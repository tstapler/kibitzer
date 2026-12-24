export function createInvoice(customerId: string, currency: string, amountCents: number, taxCents: number, dueDays: number, purchaseOrder: string, billingEmail: string, memo: string): string {
  return `${customerId}|${currency}|${amountCents}|${taxCents}|${dueDays}|${purchaseOrder}|${billingEmail}|${memo}`;
}

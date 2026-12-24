from dataclasses import dataclass

@dataclass
class InvoiceDraft:
    customer_id: str
    currency: str
    amount_cents: int
    tax_cents: int
    due_days: int
    purchase_order: str
    billing_email: str
    memo: str


def create_invoice(req: InvoiceDraft) -> str:
    return f"{req.customer_id}|{req.currency}|{req.amount_cents}|{req.tax_cents}|{req.due_days}|{req.purchase_order}|{req.billing_email}|{req.memo}"

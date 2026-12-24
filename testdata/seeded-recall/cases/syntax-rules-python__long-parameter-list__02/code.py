def create_invoice(customer_id: str, currency: str, amount_cents: int, tax_cents: int, due_days: int, purchase_order: str, billing_email: str, memo: str) -> str:
    return f"{customer_id}|{currency}|{amount_cents}|{tax_cents}|{due_days}|{purchase_order}|{billing_email}|{memo}"

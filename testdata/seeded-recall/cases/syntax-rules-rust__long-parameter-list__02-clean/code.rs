pub struct InvoiceDraft {
    pub customer_id: String,
    pub currency: String,
    pub amount_cents: i64,
    pub tax_cents: i64,
    pub due_days: i64,
    pub purchase_order: String,
    pub billing_email: String,
    pub memo: String,
}

pub fn create_invoice(req: &InvoiceDraft) -> String {
    return format!("{}|{}|{}|{}|{}|{}|{}|{}", req.customer_id, req.currency, req.amount_cents, req.tax_cents, req.due_days, req.purchase_order, req.billing_email, req.memo);
}

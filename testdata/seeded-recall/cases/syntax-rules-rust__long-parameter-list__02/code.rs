pub fn create_invoice(customer_id: &str, currency: &str, amount_cents: i64, tax_cents: i64, due_days: i64, purchase_order: &str, billing_email: &str, memo: &str) -> String {
    return format!("{}|{}|{}|{}|{}|{}|{}|{}", customer_id, currency, amount_cents, tax_cents, due_days, purchase_order, billing_email, memo);
}

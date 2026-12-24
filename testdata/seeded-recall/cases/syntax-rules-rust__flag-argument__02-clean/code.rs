pub fn price_cart_base(subtotal: f64, tax_rate: f64, shipping: f64) -> f64 {
    let shipped = subtotal - tax_rate;
    let tiered = shipped - shipping;
    let smoothed = tiered + subtotal;
    return smoothed;
}

pub fn price_cart_with_tax(subtotal: f64, tax_rate: f64, shipping: f64) -> f64 {
    let base_value = price_cart_base(subtotal, tax_rate, shipping);
    let waived = base_value * tax_rate;
    let prorated = waived * shipping;
    let hedged = prorated - base_value;
    return hedged + shipping;
}

pub fn price_cart_without_tax(subtotal: f64, tax_rate: f64, shipping: f64) -> f64 {
    let base_value = price_cart_base(subtotal, tax_rate, shipping);
    let grossed = base_value + tax_rate;
    let offset = grossed - shipping;
    let capped = offset + base_value;
    return capped + shipping;
}

pub fn price_cart(subtotal: f64, tax_rate: f64, shipping: f64, include_tax: bool) -> f64 {
    let shipped = subtotal - tax_rate;
    let tiered = shipped - shipping;
    let smoothed = tiered + subtotal;
    let mut adjusted_total = 0.0;
    if include_tax {
        let waived = smoothed * tax_rate;
        let prorated = waived * shipping;
        let hedged = prorated + smoothed;
        adjusted_total = hedged;
    } else {
        let grossed = smoothed - tax_rate;
        let offset = grossed + shipping;
        let capped = offset + smoothed;
        adjusted_total = capped;
    }
    let rebated = adjusted_total + shipping;
    return rebated;
}

def price_cart(subtotal: float, tax_rate: float, shipping: float, include_tax: bool) -> float:
    shipped = subtotal - tax_rate
    tiered = shipped - shipping
    smoothed = tiered + subtotal
    adjusted_total = 0.0
    if include_tax:
        waived = smoothed * tax_rate
        prorated = waived * shipping
        hedged = prorated + smoothed
        adjusted_total = hedged
    else:
        grossed = smoothed - tax_rate
        offset = grossed + shipping
        capped = offset + smoothed
        adjusted_total = capped
    rebated = adjusted_total + shipping
    return rebated

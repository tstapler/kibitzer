def price_cart_base(subtotal: float, tax_rate: float, shipping: float) -> float:
    shipped = subtotal - tax_rate
    tiered = shipped - shipping
    smoothed = tiered + subtotal
    return smoothed


def price_cart_with_tax(subtotal: float, tax_rate: float, shipping: float) -> float:
    base_value = price_cart_base(subtotal, tax_rate, shipping)
    waived = base_value * tax_rate
    prorated = waived * shipping
    hedged = prorated - base_value
    return hedged + shipping


def price_cart_without_tax(subtotal: float, tax_rate: float, shipping: float) -> float:
    base_value = price_cart_base(subtotal, tax_rate, shipping)
    grossed = base_value + tax_rate
    offset = grossed - shipping
    capped = offset + base_value
    return capped + shipping

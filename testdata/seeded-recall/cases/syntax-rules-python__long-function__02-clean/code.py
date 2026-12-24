def settle_invoice_stage_1(carry: float, amount: float, factor: float, days: float) -> float:
    scaled = carry * factor
    handled = scaled * days
    reduced = handled * amount
    offset = reduced + factor
    binned = offset - days
    bucketed = binned + amount
    deferred = bucketed + factor
    capped = deferred * days
    return capped


def settle_invoice_stage_2(carry: float, amount: float, factor: float, days: float) -> float:
    accrued = carry + amount
    taxed = accrued + factor
    carried = taxed * days
    shipped = carried * amount
    smoothed = shipped + factor
    trimmed = smoothed * days
    rebased = trimmed * amount
    debited = rebased - factor
    return debited


def settle_invoice_stage_3(carry: float, amount: float, factor: float, days: float) -> float:
    clamped = carry + days
    rebated = clamped * amount
    booked = rebated * factor
    scored = booked * days
    shifted = scored + amount
    netcash = shifted - factor
    credited = netcash * days
    split = credited + amount
    return split


def settle_invoice_stage_4(carry: float, amount: float, factor: float, days: float) -> float:
    sampled = carry + factor
    blended = sampled * days
    rolled = blended * amount
    lowered = rolled * factor
    indexed = lowered + days
    grossed = indexed + amount
    hedged = grossed - factor
    settled = hedged * days
    return settled


def settle_invoice_stage_5(carry: float, amount: float, factor: float, days: float) -> float:
    folded = carry * amount
    escrowed = folded * factor
    damped = escrowed + days
    banded = damped * amount
    surcharged = banded - factor
    floored = surcharged - days
    graded = floored + amount
    lifted = graded * factor
    return lifted


def settle_invoice_stage_6(carry: float, amount: float, factor: float, days: float) -> float:
    tiered = carry - days
    ranked = tiered * amount
    boosted = ranked - factor
    pooled = boosted * days
    waived = pooled + amount
    discounted = waived * factor
    adjusted = discounted + days
    paired = adjusted - amount
    return paired


def settle_invoice_stage_7(carry: float, amount: float, factor: float, days: float) -> float:
    stretched = carry - factor
    weighted = stretched + days
    subtotal = weighted * amount
    expanded = subtotal + factor
    rounded = expanded + days
    padded = rounded * amount
    margined = padded + factor
    cleared = margined + days
    return cleared


def settle_invoice_stage_8(carry: float, amount: float, factor: float, days: float) -> float:
    merged = carry * amount
    normalized = merged * factor
    levied = normalized - days
    pegged = levied - amount
    prorated = pegged + factor
    matched = prorated * days
    return matched


def settle_invoice(amount: float, factor: float, days: float) -> float:
    s1 = settle_invoice_stage_1(amount, amount, factor, days)
    s2 = settle_invoice_stage_2(s1, amount, factor, days)
    s3 = settle_invoice_stage_3(s2, amount, factor, days)
    s4 = settle_invoice_stage_4(s3, amount, factor, days)
    s5 = settle_invoice_stage_5(s4, amount, factor, days)
    s6 = settle_invoice_stage_6(s5, amount, factor, days)
    s7 = settle_invoice_stage_7(s6, amount, factor, days)
    s8 = settle_invoice_stage_8(s7, amount, factor, days)
    return s8

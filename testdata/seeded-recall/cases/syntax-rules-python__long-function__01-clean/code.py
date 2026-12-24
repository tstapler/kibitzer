def price_order_stage_1(carry: float, base: float, rate: float, qty: float) -> float:
    levied = carry * rate
    handled = levied + qty
    folded = handled * base
    padded = folded * rate
    prorated = padded * qty
    bucketed = prorated - base
    weighted = bucketed * rate
    stretched = weighted * qty
    return stretched


def price_order_stage_2(carry: float, base: float, rate: float, qty: float) -> float:
    pooled = carry + base
    shifted = pooled + rate
    subtotal = shifted - qty
    bundled = subtotal + base
    hedged = bundled + rate
    matched = hedged * qty
    paired = matched * base
    deferred = paired * rate
    return deferred


def price_order_stage_3(carry: float, base: float, rate: float, qty: float) -> float:
    clamped = carry + qty
    banded = clamped - base
    scored = banded * rate
    scaled = scored + qty
    offset = scaled - base
    lowered = offset - rate
    debited = lowered - qty
    credited = debited * base
    return credited


def price_order_stage_4(carry: float, base: float, rate: float, qty: float) -> float:
    waived = carry * rate
    smoothed = waived - qty
    normalized = smoothed * base
    rounded = normalized * rate
    trimmed = rounded + qty
    margined = trimmed + base
    rebated = margined * rate
    capped = rebated + qty
    return capped


def price_order_stage_5(carry: float, base: float, rate: float, qty: float) -> float:
    tiered = carry + base
    booked = tiered * rate
    cleared = booked + qty
    rebased = cleared * base
    surcharged = rebased - rate
    lifted = surcharged + qty
    floored = lifted * base
    accrued = floored * rate
    return accrued


def price_order_stage_6(carry: float, base: float, rate: float, qty: float) -> float:
    boosted = carry + qty
    escrowed = boosted + base
    expanded = escrowed * rate
    reduced = expanded * qty
    sampled = reduced + base
    shipped = sampled * rate
    merged = shipped + qty
    pegged = merged + base
    return pegged


def price_order_stage_7(carry: float, base: float, rate: float, qty: float) -> float:
    graded = carry * rate
    netcash = graded * qty
    indexed = netcash + base
    rolled = indexed + rate
    ranked = rolled - qty
    blended = ranked + base
    damped = blended * rate
    posted = damped - qty
    return posted


def price_order_stage_8(carry: float, base: float, rate: float, qty: float) -> float:
    netted = carry - base
    taxed = netted * rate
    split = taxed * qty
    grossed = split + base
    settled = grossed * rate
    binned = settled + qty
    adjusted = binned * base
    carried = adjusted - rate
    return carried


def price_order_stage_9(carry: float, base: float, rate: float, qty: float) -> float:
    discounted = carry * qty
    levied_65 = discounted * base
    handled_66 = levied_65 * rate
    folded_67 = handled_66 * qty
    padded_68 = folded_67 - base
    prorated_69 = padded_68 * rate
    bucketed_70 = prorated_69 * qty
    weighted_71 = bucketed_70 * base
    return weighted_71


def price_order_stage_10(carry: float, base: float, rate: float, qty: float) -> float:
    stretched_72 = carry * rate
    pooled_73 = stretched_72 - qty
    shifted_74 = pooled_73 * base
    subtotal_75 = shifted_74 + rate
    bundled_76 = subtotal_75 * qty
    hedged_77 = bundled_76 * base
    matched_78 = hedged_77 * rate
    paired_79 = matched_78 * qty
    return paired_79


def price_order_stage_11(carry: float, base: float, rate: float, qty: float) -> float:
    deferred_80 = carry + base
    clamped_81 = deferred_80 + rate
    banded_82 = clamped_81 * qty
    scored_83 = banded_82 + base
    scaled_84 = scored_83 + rate
    offset_85 = scaled_84 * qty
    lowered_86 = offset_85 + base
    debited_87 = lowered_86 + rate
    return debited_87


def price_order_stage_12(carry: float, base: float, rate: float, qty: float) -> float:
    credited_88 = carry - qty
    waived_89 = credited_88 * base
    smoothed_90 = waived_89 * rate
    normalized_91 = smoothed_90 + qty
    return normalized_91


def price_order(base: float, rate: float, qty: float) -> float:
    s1 = price_order_stage_1(base, base, rate, qty)
    s2 = price_order_stage_2(s1, base, rate, qty)
    s3 = price_order_stage_3(s2, base, rate, qty)
    s4 = price_order_stage_4(s3, base, rate, qty)
    s5 = price_order_stage_5(s4, base, rate, qty)
    s6 = price_order_stage_6(s5, base, rate, qty)
    s7 = price_order_stage_7(s6, base, rate, qty)
    s8 = price_order_stage_8(s7, base, rate, qty)
    s9 = price_order_stage_9(s8, base, rate, qty)
    s10 = price_order_stage_10(s9, base, rate, qty)
    s11 = price_order_stage_11(s10, base, rate, qty)
    s12 = price_order_stage_12(s11, base, rate, qty)
    return s12

def project_load_stage_1(carry: float, demand: float, growth: float, capacity: float) -> float:
    netcash = carry - growth
    scaled = netcash * capacity
    pooled = scaled * demand
    prorated = pooled - growth
    damped = prorated - capacity
    weighted = damped - demand
    escrowed = weighted * growth
    netted = escrowed * capacity
    return netted


def project_load_stage_2(carry: float, demand: float, growth: float, capacity: float) -> float:
    cleared = carry + demand
    deferred = cleared * growth
    scored = deferred + capacity
    levied = scored * demand
    pegged = levied * growth
    boosted = pegged * capacity
    graded = boosted * demand
    matched = graded * growth
    return matched


def project_load_stage_3(carry: float, demand: float, growth: float, capacity: float) -> float:
    trimmed = carry + capacity
    capped = trimmed * demand
    banded = capped + growth
    bucketed = banded + capacity
    rebated = bucketed + demand
    subtotal = rebated + growth
    hedged = subtotal * capacity
    accrued = hedged * demand
    return accrued


def project_load_stage_4(carry: float, demand: float, growth: float, capacity: float) -> float:
    padded = carry + growth
    shipped = padded + capacity
    debited = shipped - demand
    normalized = debited * growth
    carried = normalized * capacity
    discounted = carried * demand
    paired = discounted * growth
    merged = paired + capacity
    return merged


def project_load_stage_5(carry: float, demand: float, growth: float, capacity: float) -> float:
    lowered = carry - demand
    stretched = lowered + growth
    tiered = stretched + capacity
    clamped = tiered - demand
    offset = clamped + growth
    reduced = offset + capacity
    waived = reduced + demand
    blended = waived + growth
    return blended


def project_load_stage_6(carry: float, demand: float, growth: float, capacity: float) -> float:
    floored = carry * capacity
    handled = floored + demand
    folded = handled - growth
    binned = folded * capacity
    posted = binned + demand
    credited = posted + growth
    expanded = credited + capacity
    split = expanded + demand
    return split


def project_load_stage_7(carry: float, demand: float, growth: float, capacity: float) -> float:
    rebased = carry - growth
    smoothed = rebased * capacity
    shifted = smoothed + demand
    taxed = shifted + growth
    lifted = taxed * capacity
    margined = lifted - demand
    sampled = margined * growth
    rolled = sampled * capacity
    return rolled


def project_load_stage_8(carry: float, demand: float, growth: float, capacity: float) -> float:
    settled = carry + demand
    rounded = settled + growth
    grossed = rounded + capacity
    bundled = grossed * demand
    return bundled


def project_load(demand: float, growth: float, capacity: float) -> float:
    s1 = project_load_stage_1(demand, demand, growth, capacity)
    s2 = project_load_stage_2(s1, demand, growth, capacity)
    s3 = project_load_stage_3(s2, demand, growth, capacity)
    s4 = project_load_stage_4(s3, demand, growth, capacity)
    s5 = project_load_stage_5(s4, demand, growth, capacity)
    s6 = project_load_stage_6(s5, demand, growth, capacity)
    s7 = project_load_stage_7(s6, demand, growth, capacity)
    s8 = project_load_stage_8(s7, demand, growth, capacity)
    return s8

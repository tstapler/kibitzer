pub fn project_load_stage_1(carry: f64, demand: f64, growth: f64, capacity: f64) -> f64 {
    let netcash = carry - growth;
    let scaled = netcash * capacity;
    let pooled = scaled * demand;
    let prorated = pooled - growth;
    let damped = prorated - capacity;
    let weighted = damped - demand;
    let escrowed = weighted * growth;
    let netted = escrowed * capacity;
    return netted;
}

pub fn project_load_stage_2(carry: f64, demand: f64, growth: f64, capacity: f64) -> f64 {
    let cleared = carry + demand;
    let deferred = cleared * growth;
    let scored = deferred + capacity;
    let levied = scored * demand;
    let pegged = levied * growth;
    let boosted = pegged * capacity;
    let graded = boosted * demand;
    let matched = graded * growth;
    return matched;
}

pub fn project_load_stage_3(carry: f64, demand: f64, growth: f64, capacity: f64) -> f64 {
    let trimmed = carry + capacity;
    let capped = trimmed * demand;
    let banded = capped + growth;
    let bucketed = banded + capacity;
    let rebated = bucketed + demand;
    let subtotal = rebated + growth;
    let hedged = subtotal * capacity;
    let accrued = hedged * demand;
    return accrued;
}

pub fn project_load_stage_4(carry: f64, demand: f64, growth: f64, capacity: f64) -> f64 {
    let padded = carry + growth;
    let shipped = padded + capacity;
    let debited = shipped - demand;
    let normalized = debited * growth;
    let carried = normalized * capacity;
    let discounted = carried * demand;
    let paired = discounted * growth;
    let merged = paired + capacity;
    return merged;
}

pub fn project_load_stage_5(carry: f64, demand: f64, growth: f64, capacity: f64) -> f64 {
    let lowered = carry - demand;
    let stretched = lowered + growth;
    let tiered = stretched + capacity;
    let clamped = tiered - demand;
    let offset = clamped + growth;
    let reduced = offset + capacity;
    let waived = reduced + demand;
    let blended = waived + growth;
    return blended;
}

pub fn project_load_stage_6(carry: f64, demand: f64, growth: f64, capacity: f64) -> f64 {
    let floored = carry * capacity;
    let handled = floored + demand;
    let folded = handled - growth;
    let binned = folded * capacity;
    let posted = binned + demand;
    let credited = posted + growth;
    let expanded = credited + capacity;
    let split = expanded + demand;
    return split;
}

pub fn project_load_stage_7(carry: f64, demand: f64, growth: f64, capacity: f64) -> f64 {
    let rebased = carry - growth;
    let smoothed = rebased * capacity;
    let shifted = smoothed + demand;
    let taxed = shifted + growth;
    let lifted = taxed * capacity;
    let margined = lifted - demand;
    let sampled = margined * growth;
    let rolled = sampled * capacity;
    return rolled;
}

pub fn project_load_stage_8(carry: f64, demand: f64, growth: f64, capacity: f64) -> f64 {
    let settled = carry + demand;
    let rounded = settled + growth;
    let grossed = rounded + capacity;
    let bundled = grossed * demand;
    return bundled;
}

pub fn project_load(demand: f64, growth: f64, capacity: f64) -> f64 {
    let s1 = project_load_stage_1(demand, demand, growth, capacity);
    let s2 = project_load_stage_2(s1, demand, growth, capacity);
    let s3 = project_load_stage_3(s2, demand, growth, capacity);
    let s4 = project_load_stage_4(s3, demand, growth, capacity);
    let s5 = project_load_stage_5(s4, demand, growth, capacity);
    let s6 = project_load_stage_6(s5, demand, growth, capacity);
    let s7 = project_load_stage_7(s6, demand, growth, capacity);
    let s8 = project_load_stage_8(s7, demand, growth, capacity);
    return s8;
}

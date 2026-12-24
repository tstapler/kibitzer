pub fn settle_invoice_stage_1(carry: f64, amount: f64, factor: f64, days: f64) -> f64 {
    let scaled = carry * factor;
    let handled = scaled * days;
    let reduced = handled * amount;
    let offset = reduced + factor;
    let binned = offset - days;
    let bucketed = binned + amount;
    let deferred = bucketed + factor;
    let capped = deferred * days;
    return capped;
}

pub fn settle_invoice_stage_2(carry: f64, amount: f64, factor: f64, days: f64) -> f64 {
    let accrued = carry + amount;
    let taxed = accrued + factor;
    let carried = taxed * days;
    let shipped = carried * amount;
    let smoothed = shipped + factor;
    let trimmed = smoothed * days;
    let rebased = trimmed * amount;
    let debited = rebased - factor;
    return debited;
}

pub fn settle_invoice_stage_3(carry: f64, amount: f64, factor: f64, days: f64) -> f64 {
    let clamped = carry + days;
    let rebated = clamped * amount;
    let booked = rebated * factor;
    let scored = booked * days;
    let shifted = scored + amount;
    let netcash = shifted - factor;
    let credited = netcash * days;
    let split = credited + amount;
    return split;
}

pub fn settle_invoice_stage_4(carry: f64, amount: f64, factor: f64, days: f64) -> f64 {
    let sampled = carry + factor;
    let blended = sampled * days;
    let rolled = blended * amount;
    let lowered = rolled * factor;
    let indexed = lowered + days;
    let grossed = indexed + amount;
    let hedged = grossed - factor;
    let settled = hedged * days;
    return settled;
}

pub fn settle_invoice_stage_5(carry: f64, amount: f64, factor: f64, days: f64) -> f64 {
    let folded = carry * amount;
    let escrowed = folded * factor;
    let damped = escrowed + days;
    let banded = damped * amount;
    let surcharged = banded - factor;
    let floored = surcharged - days;
    let graded = floored + amount;
    let lifted = graded * factor;
    return lifted;
}

pub fn settle_invoice_stage_6(carry: f64, amount: f64, factor: f64, days: f64) -> f64 {
    let tiered = carry - days;
    let ranked = tiered * amount;
    let boosted = ranked - factor;
    let pooled = boosted * days;
    let waived = pooled + amount;
    let discounted = waived * factor;
    let adjusted = discounted + days;
    let paired = adjusted - amount;
    return paired;
}

pub fn settle_invoice_stage_7(carry: f64, amount: f64, factor: f64, days: f64) -> f64 {
    let stretched = carry - factor;
    let weighted = stretched + days;
    let subtotal = weighted * amount;
    let expanded = subtotal + factor;
    let rounded = expanded + days;
    let padded = rounded * amount;
    let margined = padded + factor;
    let cleared = margined + days;
    return cleared;
}

pub fn settle_invoice_stage_8(carry: f64, amount: f64, factor: f64, days: f64) -> f64 {
    let merged = carry * amount;
    let normalized = merged * factor;
    let levied = normalized - days;
    let pegged = levied - amount;
    let prorated = pegged + factor;
    let matched = prorated * days;
    return matched;
}

pub fn settle_invoice(amount: f64, factor: f64, days: f64) -> f64 {
    let s1 = settle_invoice_stage_1(amount, amount, factor, days);
    let s2 = settle_invoice_stage_2(s1, amount, factor, days);
    let s3 = settle_invoice_stage_3(s2, amount, factor, days);
    let s4 = settle_invoice_stage_4(s3, amount, factor, days);
    let s5 = settle_invoice_stage_5(s4, amount, factor, days);
    let s6 = settle_invoice_stage_6(s5, amount, factor, days);
    let s7 = settle_invoice_stage_7(s6, amount, factor, days);
    let s8 = settle_invoice_stage_8(s7, amount, factor, days);
    return s8;
}

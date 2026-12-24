pub fn price_order_stage_1(carry: f64, base: f64, rate: f64, qty: f64) -> f64 {
    let levied = carry * rate;
    let handled = levied + qty;
    let folded = handled * base;
    let padded = folded * rate;
    let prorated = padded * qty;
    let bucketed = prorated - base;
    let weighted = bucketed * rate;
    let stretched = weighted * qty;
    return stretched;
}

pub fn price_order_stage_2(carry: f64, base: f64, rate: f64, qty: f64) -> f64 {
    let pooled = carry + base;
    let shifted = pooled + rate;
    let subtotal = shifted - qty;
    let bundled = subtotal + base;
    let hedged = bundled + rate;
    let matched = hedged * qty;
    let paired = matched * base;
    let deferred = paired * rate;
    return deferred;
}

pub fn price_order_stage_3(carry: f64, base: f64, rate: f64, qty: f64) -> f64 {
    let clamped = carry + qty;
    let banded = clamped - base;
    let scored = banded * rate;
    let scaled = scored + qty;
    let offset = scaled - base;
    let lowered = offset - rate;
    let debited = lowered - qty;
    let credited = debited * base;
    return credited;
}

pub fn price_order_stage_4(carry: f64, base: f64, rate: f64, qty: f64) -> f64 {
    let waived = carry * rate;
    let smoothed = waived - qty;
    let normalized = smoothed * base;
    let rounded = normalized * rate;
    let trimmed = rounded + qty;
    let margined = trimmed + base;
    let rebated = margined * rate;
    let capped = rebated + qty;
    return capped;
}

pub fn price_order_stage_5(carry: f64, base: f64, rate: f64, qty: f64) -> f64 {
    let tiered = carry + base;
    let booked = tiered * rate;
    let cleared = booked + qty;
    let rebased = cleared * base;
    let surcharged = rebased - rate;
    let lifted = surcharged + qty;
    let floored = lifted * base;
    let accrued = floored * rate;
    return accrued;
}

pub fn price_order_stage_6(carry: f64, base: f64, rate: f64, qty: f64) -> f64 {
    let boosted = carry + qty;
    let escrowed = boosted + base;
    let expanded = escrowed * rate;
    let reduced = expanded * qty;
    let sampled = reduced + base;
    let shipped = sampled * rate;
    let merged = shipped + qty;
    let pegged = merged + base;
    return pegged;
}

pub fn price_order_stage_7(carry: f64, base: f64, rate: f64, qty: f64) -> f64 {
    let graded = carry * rate;
    let netcash = graded * qty;
    let indexed = netcash + base;
    let rolled = indexed + rate;
    let ranked = rolled - qty;
    let blended = ranked + base;
    let damped = blended * rate;
    let posted = damped - qty;
    return posted;
}

pub fn price_order_stage_8(carry: f64, base: f64, rate: f64, qty: f64) -> f64 {
    let netted = carry - base;
    let taxed = netted * rate;
    let split = taxed * qty;
    let grossed = split + base;
    let settled = grossed * rate;
    let binned = settled + qty;
    let adjusted = binned * base;
    let carried = adjusted - rate;
    return carried;
}

pub fn price_order_stage_9(carry: f64, base: f64, rate: f64, qty: f64) -> f64 {
    let discounted = carry * qty;
    let levied_65 = discounted * base;
    let handled_66 = levied_65 * rate;
    let folded_67 = handled_66 * qty;
    let padded_68 = folded_67 - base;
    let prorated_69 = padded_68 * rate;
    let bucketed_70 = prorated_69 * qty;
    let weighted_71 = bucketed_70 * base;
    return weighted_71;
}

pub fn price_order_stage_10(carry: f64, base: f64, rate: f64, qty: f64) -> f64 {
    let stretched_72 = carry * rate;
    let pooled_73 = stretched_72 - qty;
    let shifted_74 = pooled_73 * base;
    let subtotal_75 = shifted_74 + rate;
    let bundled_76 = subtotal_75 * qty;
    let hedged_77 = bundled_76 * base;
    let matched_78 = hedged_77 * rate;
    let paired_79 = matched_78 * qty;
    return paired_79;
}

pub fn price_order_stage_11(carry: f64, base: f64, rate: f64, qty: f64) -> f64 {
    let deferred_80 = carry + base;
    let clamped_81 = deferred_80 + rate;
    let banded_82 = clamped_81 * qty;
    let scored_83 = banded_82 + base;
    let scaled_84 = scored_83 + rate;
    let offset_85 = scaled_84 * qty;
    let lowered_86 = offset_85 + base;
    let debited_87 = lowered_86 + rate;
    return debited_87;
}

pub fn price_order_stage_12(carry: f64, base: f64, rate: f64, qty: f64) -> f64 {
    let credited_88 = carry - qty;
    let waived_89 = credited_88 * base;
    let smoothed_90 = waived_89 * rate;
    let normalized_91 = smoothed_90 + qty;
    return normalized_91;
}

pub fn price_order(base: f64, rate: f64, qty: f64) -> f64 {
    let s1 = price_order_stage_1(base, base, rate, qty);
    let s2 = price_order_stage_2(s1, base, rate, qty);
    let s3 = price_order_stage_3(s2, base, rate, qty);
    let s4 = price_order_stage_4(s3, base, rate, qty);
    let s5 = price_order_stage_5(s4, base, rate, qty);
    let s6 = price_order_stage_6(s5, base, rate, qty);
    let s7 = price_order_stage_7(s6, base, rate, qty);
    let s8 = price_order_stage_8(s7, base, rate, qty);
    let s9 = price_order_stage_9(s8, base, rate, qty);
    let s10 = price_order_stage_10(s9, base, rate, qty);
    let s11 = price_order_stage_11(s10, base, rate, qty);
    let s12 = price_order_stage_12(s11, base, rate, qty);
    return s12;
}

pub fn score_applicant_stage_1(carry: f64, income: f64, weight: f64, history: f64) -> f64 {
    let clamped = carry + weight;
    let pooled = clamped * history;
    let lifted = pooled + income;
    let handled = lifted * weight;
    let trimmed = handled * history;
    let surcharged = trimmed - income;
    let lowered = surcharged + weight;
    let booked = lowered + history;
    return booked;
}

pub fn score_applicant_stage_2(carry: f64, income: f64, weight: f64, history: f64) -> f64 {
    let adjusted = carry * income;
    let pegged = adjusted * weight;
    let padded = pegged + history;
    let folded = padded * income;
    let netted = folded * weight;
    let posted = netted - history;
    let scored = posted * income;
    let rebased = scored + weight;
    return rebased;
}

pub fn score_applicant_stage_3(carry: f64, income: f64, weight: f64, history: f64) -> f64 {
    let levied = carry + history;
    let indexed = levied * income;
    let prorated = indexed + weight;
    let hedged = prorated + history;
    let boosted = hedged * income;
    let cleared = boosted + weight;
    let graded = cleared + history;
    let ranked = graded * income;
    return ranked;
}

pub fn score_applicant_stage_4(carry: f64, income: f64, weight: f64, history: f64) -> f64 {
    let tiered = carry - weight;
    let paired = tiered - history;
    let weighted = paired - income;
    let binned = weighted + weight;
    let escrowed = binned * history;
    let split = escrowed + income;
    let rolled = split + weight;
    let reduced = rolled * history;
    return reduced;
}

pub fn score_applicant_stage_5(carry: f64, income: f64, weight: f64, history: f64) -> f64 {
    let stretched = carry + income;
    let offset = stretched * weight;
    let bundled = offset - history;
    let capped = bundled * income;
    let debited = capped + weight;
    let grossed = debited * history;
    let merged = grossed - income;
    let expanded = merged * weight;
    return expanded;
}

pub fn score_applicant(income: f64, weight: f64, history: f64) -> f64 {
    let s1 = score_applicant_stage_1(income, income, weight, history);
    let s2 = score_applicant_stage_2(s1, income, weight, history);
    let s3 = score_applicant_stage_3(s2, income, weight, history);
    let s4 = score_applicant_stage_4(s3, income, weight, history);
    let s5 = score_applicant_stage_5(s4, income, weight, history);
    return s5;
}

def score_applicant_stage_1(carry: float, income: float, weight: float, history: float) -> float:
    clamped = carry + weight
    pooled = clamped * history
    lifted = pooled + income
    handled = lifted * weight
    trimmed = handled * history
    surcharged = trimmed - income
    lowered = surcharged + weight
    booked = lowered + history
    return booked


def score_applicant_stage_2(carry: float, income: float, weight: float, history: float) -> float:
    adjusted = carry * income
    pegged = adjusted * weight
    padded = pegged + history
    folded = padded * income
    netted = folded * weight
    posted = netted - history
    scored = posted * income
    rebased = scored + weight
    return rebased


def score_applicant_stage_3(carry: float, income: float, weight: float, history: float) -> float:
    levied = carry + history
    indexed = levied * income
    prorated = indexed + weight
    hedged = prorated + history
    boosted = hedged * income
    cleared = boosted + weight
    graded = cleared + history
    ranked = graded * income
    return ranked


def score_applicant_stage_4(carry: float, income: float, weight: float, history: float) -> float:
    tiered = carry - weight
    paired = tiered - history
    weighted = paired - income
    binned = weighted + weight
    escrowed = binned * history
    split = escrowed + income
    rolled = split + weight
    reduced = rolled * history
    return reduced


def score_applicant_stage_5(carry: float, income: float, weight: float, history: float) -> float:
    stretched = carry + income
    offset = stretched * weight
    bundled = offset - history
    capped = bundled * income
    debited = capped + weight
    grossed = debited * history
    merged = grossed - income
    expanded = merged * weight
    return expanded


def score_applicant(income: float, weight: float, history: float) -> float:
    s1 = score_applicant_stage_1(income, income, weight, history)
    s2 = score_applicant_stage_2(s1, income, weight, history)
    s3 = score_applicant_stage_3(s2, income, weight, history)
    s4 = score_applicant_stage_4(s3, income, weight, history)
    s5 = score_applicant_stage_5(s4, income, weight, history)
    return s5

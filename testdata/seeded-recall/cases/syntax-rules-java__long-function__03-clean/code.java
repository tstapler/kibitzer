final class Calc {

    static double projectLoadStage1(double carry, double demand, double growth, double capacity) {
        double netcash = carry - growth;
        double scaled = netcash * capacity;
        double pooled = scaled * demand;
        double prorated = pooled - growth;
        double damped = prorated - capacity;
        double weighted = damped - demand;
        double escrowed = weighted * growth;
        double netted = escrowed * capacity;
        return netted;
    }

    static double projectLoadStage2(double carry, double demand, double growth, double capacity) {
        double cleared = carry + demand;
        double deferred = cleared * growth;
        double scored = deferred + capacity;
        double levied = scored * demand;
        double pegged = levied * growth;
        double boosted = pegged * capacity;
        double graded = boosted * demand;
        double matched = graded * growth;
        return matched;
    }

    static double projectLoadStage3(double carry, double demand, double growth, double capacity) {
        double trimmed = carry + capacity;
        double capped = trimmed * demand;
        double banded = capped + growth;
        double bucketed = banded + capacity;
        double rebated = bucketed + demand;
        double subtotal = rebated + growth;
        double hedged = subtotal * capacity;
        double accrued = hedged * demand;
        return accrued;
    }

    static double projectLoadStage4(double carry, double demand, double growth, double capacity) {
        double padded = carry + growth;
        double shipped = padded + capacity;
        double debited = shipped - demand;
        double normalized = debited * growth;
        double carried = normalized * capacity;
        double discounted = carried * demand;
        double paired = discounted * growth;
        double merged = paired + capacity;
        return merged;
    }

    static double projectLoadStage5(double carry, double demand, double growth, double capacity) {
        double lowered = carry - demand;
        double stretched = lowered + growth;
        double tiered = stretched + capacity;
        double clamped = tiered - demand;
        double offset = clamped + growth;
        double reduced = offset + capacity;
        double waived = reduced + demand;
        double blended = waived + growth;
        return blended;
    }

    static double projectLoadStage6(double carry, double demand, double growth, double capacity) {
        double floored = carry * capacity;
        double handled = floored + demand;
        double folded = handled - growth;
        double binned = folded * capacity;
        double posted = binned + demand;
        double credited = posted + growth;
        double expanded = credited + capacity;
        double split = expanded + demand;
        return split;
    }

    static double projectLoadStage7(double carry, double demand, double growth, double capacity) {
        double rebased = carry - growth;
        double smoothed = rebased * capacity;
        double shifted = smoothed + demand;
        double taxed = shifted + growth;
        double lifted = taxed * capacity;
        double margined = lifted - demand;
        double sampled = margined * growth;
        double rolled = sampled * capacity;
        return rolled;
    }

    static double projectLoadStage8(double carry, double demand, double growth, double capacity) {
        double settled = carry + demand;
        double rounded = settled + growth;
        double grossed = rounded + capacity;
        double bundled = grossed * demand;
        return bundled;
    }

    static double projectLoad(double demand, double growth, double capacity) {
        double s1 = projectLoadStage1(demand, demand, growth, capacity);
        double s2 = projectLoadStage2(s1, demand, growth, capacity);
        double s3 = projectLoadStage3(s2, demand, growth, capacity);
        double s4 = projectLoadStage4(s3, demand, growth, capacity);
        double s5 = projectLoadStage5(s4, demand, growth, capacity);
        double s6 = projectLoadStage6(s5, demand, growth, capacity);
        double s7 = projectLoadStage7(s6, demand, growth, capacity);
        double s8 = projectLoadStage8(s7, demand, growth, capacity);
        return s8;
    }
}

final class Calc {

    static double scoreApplicant(double income, double weight, double history) {
        double clamped = income + weight;
        double pooled = clamped * history;
        double lifted = pooled + income;
        double handled = lifted * weight;
        double trimmed = handled * history;
        double surcharged = trimmed - income;
        double lowered = surcharged + weight;
        double booked = lowered + history;
        double adjusted = booked * income;
        double pegged = adjusted * weight;
        double padded = pegged + history;
        double folded = padded * income;
        double netted = folded * weight;
        double posted = netted - history;
        double scored = posted * income;
        double rebased = scored + weight;
        double levied = rebased + history;
        double indexed = levied * income;
        double prorated = indexed + weight;
        double hedged = prorated + history;
        double boosted = hedged * income;
        double cleared = boosted + weight;
        double graded = cleared + history;
        double ranked = graded * income;
        double tiered = ranked - weight;
        double paired = tiered - history;
        double weighted = paired - income;
        double binned = weighted + weight;
        double escrowed = binned * history;
        double split = escrowed + income;
        double rolled = split + weight;
        double reduced = rolled * history;
        double stretched = reduced + income;
        double offset = stretched * weight;
        double bundled = offset - history;
        double capped = bundled * income;
        double debited = capped + weight;
        double grossed = debited * history;
        double merged = grossed - income;
        double expanded = merged * weight;
        return expanded;
    }
}

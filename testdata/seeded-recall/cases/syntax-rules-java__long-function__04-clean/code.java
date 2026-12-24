final class Calc {

    static double scoreApplicantStage1(double carry, double income, double weight, double history) {
        double clamped = carry + weight;
        double pooled = clamped * history;
        double lifted = pooled + income;
        double handled = lifted * weight;
        double trimmed = handled * history;
        double surcharged = trimmed - income;
        double lowered = surcharged + weight;
        double booked = lowered + history;
        return booked;
    }

    static double scoreApplicantStage2(double carry, double income, double weight, double history) {
        double adjusted = carry * income;
        double pegged = adjusted * weight;
        double padded = pegged + history;
        double folded = padded * income;
        double netted = folded * weight;
        double posted = netted - history;
        double scored = posted * income;
        double rebased = scored + weight;
        return rebased;
    }

    static double scoreApplicantStage3(double carry, double income, double weight, double history) {
        double levied = carry + history;
        double indexed = levied * income;
        double prorated = indexed + weight;
        double hedged = prorated + history;
        double boosted = hedged * income;
        double cleared = boosted + weight;
        double graded = cleared + history;
        double ranked = graded * income;
        return ranked;
    }

    static double scoreApplicantStage4(double carry, double income, double weight, double history) {
        double tiered = carry - weight;
        double paired = tiered - history;
        double weighted = paired - income;
        double binned = weighted + weight;
        double escrowed = binned * history;
        double split = escrowed + income;
        double rolled = split + weight;
        double reduced = rolled * history;
        return reduced;
    }

    static double scoreApplicantStage5(double carry, double income, double weight, double history) {
        double stretched = carry + income;
        double offset = stretched * weight;
        double bundled = offset - history;
        double capped = bundled * income;
        double debited = capped + weight;
        double grossed = debited * history;
        double merged = grossed - income;
        double expanded = merged * weight;
        return expanded;
    }

    static double scoreApplicant(double income, double weight, double history) {
        double s1 = scoreApplicantStage1(income, income, weight, history);
        double s2 = scoreApplicantStage2(s1, income, weight, history);
        double s3 = scoreApplicantStage3(s2, income, weight, history);
        double s4 = scoreApplicantStage4(s3, income, weight, history);
        double s5 = scoreApplicantStage5(s4, income, weight, history);
        return s5;
    }
}

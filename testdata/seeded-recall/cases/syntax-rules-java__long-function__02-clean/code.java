final class Calc {

    static double settleInvoiceStage1(double carry, double amount, double factor, double days) {
        double scaled = carry * factor;
        double handled = scaled * days;
        double reduced = handled * amount;
        double offset = reduced + factor;
        double binned = offset - days;
        double bucketed = binned + amount;
        double deferred = bucketed + factor;
        double capped = deferred * days;
        return capped;
    }

    static double settleInvoiceStage2(double carry, double amount, double factor, double days) {
        double accrued = carry + amount;
        double taxed = accrued + factor;
        double carried = taxed * days;
        double shipped = carried * amount;
        double smoothed = shipped + factor;
        double trimmed = smoothed * days;
        double rebased = trimmed * amount;
        double debited = rebased - factor;
        return debited;
    }

    static double settleInvoiceStage3(double carry, double amount, double factor, double days) {
        double clamped = carry + days;
        double rebated = clamped * amount;
        double booked = rebated * factor;
        double scored = booked * days;
        double shifted = scored + amount;
        double netcash = shifted - factor;
        double credited = netcash * days;
        double split = credited + amount;
        return split;
    }

    static double settleInvoiceStage4(double carry, double amount, double factor, double days) {
        double sampled = carry + factor;
        double blended = sampled * days;
        double rolled = blended * amount;
        double lowered = rolled * factor;
        double indexed = lowered + days;
        double grossed = indexed + amount;
        double hedged = grossed - factor;
        double settled = hedged * days;
        return settled;
    }

    static double settleInvoiceStage5(double carry, double amount, double factor, double days) {
        double folded = carry * amount;
        double escrowed = folded * factor;
        double damped = escrowed + days;
        double banded = damped * amount;
        double surcharged = banded - factor;
        double floored = surcharged - days;
        double graded = floored + amount;
        double lifted = graded * factor;
        return lifted;
    }

    static double settleInvoiceStage6(double carry, double amount, double factor, double days) {
        double tiered = carry - days;
        double ranked = tiered * amount;
        double boosted = ranked - factor;
        double pooled = boosted * days;
        double waived = pooled + amount;
        double discounted = waived * factor;
        double adjusted = discounted + days;
        double paired = adjusted - amount;
        return paired;
    }

    static double settleInvoiceStage7(double carry, double amount, double factor, double days) {
        double stretched = carry - factor;
        double weighted = stretched + days;
        double subtotal = weighted * amount;
        double expanded = subtotal + factor;
        double rounded = expanded + days;
        double padded = rounded * amount;
        double margined = padded + factor;
        double cleared = margined + days;
        return cleared;
    }

    static double settleInvoiceStage8(double carry, double amount, double factor, double days) {
        double merged = carry * amount;
        double normalized = merged * factor;
        double levied = normalized - days;
        double pegged = levied - amount;
        double prorated = pegged + factor;
        double matched = prorated * days;
        return matched;
    }

    static double settleInvoice(double amount, double factor, double days) {
        double s1 = settleInvoiceStage1(amount, amount, factor, days);
        double s2 = settleInvoiceStage2(s1, amount, factor, days);
        double s3 = settleInvoiceStage3(s2, amount, factor, days);
        double s4 = settleInvoiceStage4(s3, amount, factor, days);
        double s5 = settleInvoiceStage5(s4, amount, factor, days);
        double s6 = settleInvoiceStage6(s5, amount, factor, days);
        double s7 = settleInvoiceStage7(s6, amount, factor, days);
        double s8 = settleInvoiceStage8(s7, amount, factor, days);
        return s8;
    }
}

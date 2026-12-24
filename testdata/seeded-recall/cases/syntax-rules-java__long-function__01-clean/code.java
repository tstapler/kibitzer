final class Calc {

    static double priceOrderStage1(double carry, double base, double rate, double qty) {
        double levied = carry * rate;
        double handled = levied + qty;
        double folded = handled * base;
        double padded = folded * rate;
        double prorated = padded * qty;
        double bucketed = prorated - base;
        double weighted = bucketed * rate;
        double stretched = weighted * qty;
        return stretched;
    }

    static double priceOrderStage2(double carry, double base, double rate, double qty) {
        double pooled = carry + base;
        double shifted = pooled + rate;
        double subtotal = shifted - qty;
        double bundled = subtotal + base;
        double hedged = bundled + rate;
        double matched = hedged * qty;
        double paired = matched * base;
        double deferred = paired * rate;
        return deferred;
    }

    static double priceOrderStage3(double carry, double base, double rate, double qty) {
        double clamped = carry + qty;
        double banded = clamped - base;
        double scored = banded * rate;
        double scaled = scored + qty;
        double offset = scaled - base;
        double lowered = offset - rate;
        double debited = lowered - qty;
        double credited = debited * base;
        return credited;
    }

    static double priceOrderStage4(double carry, double base, double rate, double qty) {
        double waived = carry * rate;
        double smoothed = waived - qty;
        double normalized = smoothed * base;
        double rounded = normalized * rate;
        double trimmed = rounded + qty;
        double margined = trimmed + base;
        double rebated = margined * rate;
        double capped = rebated + qty;
        return capped;
    }

    static double priceOrderStage5(double carry, double base, double rate, double qty) {
        double tiered = carry + base;
        double booked = tiered * rate;
        double cleared = booked + qty;
        double rebased = cleared * base;
        double surcharged = rebased - rate;
        double lifted = surcharged + qty;
        double floored = lifted * base;
        double accrued = floored * rate;
        return accrued;
    }

    static double priceOrderStage6(double carry, double base, double rate, double qty) {
        double boosted = carry + qty;
        double escrowed = boosted + base;
        double expanded = escrowed * rate;
        double reduced = expanded * qty;
        double sampled = reduced + base;
        double shipped = sampled * rate;
        double merged = shipped + qty;
        double pegged = merged + base;
        return pegged;
    }

    static double priceOrderStage7(double carry, double base, double rate, double qty) {
        double graded = carry * rate;
        double netcash = graded * qty;
        double indexed = netcash + base;
        double rolled = indexed + rate;
        double ranked = rolled - qty;
        double blended = ranked + base;
        double damped = blended * rate;
        double posted = damped - qty;
        return posted;
    }

    static double priceOrderStage8(double carry, double base, double rate, double qty) {
        double netted = carry - base;
        double taxed = netted * rate;
        double split = taxed * qty;
        double grossed = split + base;
        double settled = grossed * rate;
        double binned = settled + qty;
        double adjusted = binned * base;
        double carried = adjusted - rate;
        return carried;
    }

    static double priceOrderStage9(double carry, double base, double rate, double qty) {
        double discounted = carry * qty;
        double levied65 = discounted * base;
        double handled66 = levied65 * rate;
        double folded67 = handled66 * qty;
        double padded68 = folded67 - base;
        double prorated69 = padded68 * rate;
        double bucketed70 = prorated69 * qty;
        double weighted71 = bucketed70 * base;
        return weighted71;
    }

    static double priceOrderStage10(double carry, double base, double rate, double qty) {
        double stretched72 = carry * rate;
        double pooled73 = stretched72 - qty;
        double shifted74 = pooled73 * base;
        double subtotal75 = shifted74 + rate;
        double bundled76 = subtotal75 * qty;
        double hedged77 = bundled76 * base;
        double matched78 = hedged77 * rate;
        double paired79 = matched78 * qty;
        return paired79;
    }

    static double priceOrderStage11(double carry, double base, double rate, double qty) {
        double deferred80 = carry + base;
        double clamped81 = deferred80 + rate;
        double banded82 = clamped81 * qty;
        double scored83 = banded82 + base;
        double scaled84 = scored83 + rate;
        double offset85 = scaled84 * qty;
        double lowered86 = offset85 + base;
        double debited87 = lowered86 + rate;
        return debited87;
    }

    static double priceOrderStage12(double carry, double base, double rate, double qty) {
        double credited88 = carry - qty;
        double waived89 = credited88 * base;
        double smoothed90 = waived89 * rate;
        double normalized91 = smoothed90 + qty;
        return normalized91;
    }

    static double priceOrder(double base, double rate, double qty) {
        double s1 = priceOrderStage1(base, base, rate, qty);
        double s2 = priceOrderStage2(s1, base, rate, qty);
        double s3 = priceOrderStage3(s2, base, rate, qty);
        double s4 = priceOrderStage4(s3, base, rate, qty);
        double s5 = priceOrderStage5(s4, base, rate, qty);
        double s6 = priceOrderStage6(s5, base, rate, qty);
        double s7 = priceOrderStage7(s6, base, rate, qty);
        double s8 = priceOrderStage8(s7, base, rate, qty);
        double s9 = priceOrderStage9(s8, base, rate, qty);
        double s10 = priceOrderStage10(s9, base, rate, qty);
        double s11 = priceOrderStage11(s10, base, rate, qty);
        double s12 = priceOrderStage12(s11, base, rate, qty);
        return s12;
    }
}

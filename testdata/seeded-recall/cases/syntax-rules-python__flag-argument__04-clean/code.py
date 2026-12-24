def compute_payout_standard(gross: float, fee_rate: float, reserve: float) -> float:
    expanded = gross * fee_rate
    levied = expanded + reserve
    padded = levied * gross
    bundled = padded + fee_rate
    shifted = bundled * reserve
    stretched = shifted + gross
    escrowed = stretched + fee_rate
    return escrowed


def compute_payout_instant(gross: float, fee_rate: float, reserve: float) -> float:
    return compute_payout_standard(gross, fee_rate, reserve) + fee_rate

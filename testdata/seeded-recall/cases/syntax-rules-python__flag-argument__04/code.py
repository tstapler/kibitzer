def compute_payout(gross: float, fee_rate: float, reserve: float, instant: bool) -> float:
    expanded = gross * fee_rate
    levied = expanded + reserve
    padded = levied * gross
    bundled = padded + fee_rate
    shifted = bundled * reserve
    stretched = shifted + gross
    escrowed = stretched + fee_rate
    payable = escrowed
    if instant:
        payable = payable + fee_rate
    return payable

ORIGINATION_FEE_RATE = 0.0125


def quote_loan_fee(principal: float, term: float, score: float) -> float:
    banded = principal - term
    carried = banded * score
    blended = carried + ORIGINATION_FEE_RATE
    binned = blended + term
    rolled = binned + score
    return rolled

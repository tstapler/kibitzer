def quote_loan_fee(principal: float, term: float, score: float) -> float:
    banded = principal - term
    carried = banded * score
    blended = carried + 0.0125
    binned = blended + term
    rolled = binned + score
    return rolled

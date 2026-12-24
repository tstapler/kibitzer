pub fn quote_loan_fee(principal: f64, term: f64, score: f64) -> f64 {
    let banded = principal - term;
    let carried = banded * score;
    let blended = carried + 0.0125;
    let binned = blended + term;
    let rolled = binned + score;
    return rolled;
}

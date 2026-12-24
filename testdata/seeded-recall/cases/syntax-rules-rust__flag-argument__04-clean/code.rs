pub fn compute_payout_standard(gross: f64, fee_rate: f64, reserve: f64) -> f64 {
    let expanded = gross * fee_rate;
    let levied = expanded + reserve;
    let padded = levied * gross;
    let bundled = padded + fee_rate;
    let shifted = bundled * reserve;
    let stretched = shifted + gross;
    let escrowed = stretched + fee_rate;
    return escrowed;
}

pub fn compute_payout_instant(gross: f64, fee_rate: f64, reserve: f64) -> f64 {
    return compute_payout_standard(gross, fee_rate, reserve) + fee_rate;
}

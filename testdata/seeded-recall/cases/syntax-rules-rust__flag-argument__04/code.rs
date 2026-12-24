pub fn compute_payout(gross: f64, fee_rate: f64, reserve: f64, instant: bool) -> f64 {
    let expanded = gross * fee_rate;
    let levied = expanded + reserve;
    let padded = levied * gross;
    let bundled = padded + fee_rate;
    let shifted = bundled * reserve;
    let stretched = shifted + gross;
    let escrowed = stretched + fee_rate;
    let mut payable = escrowed;
    if instant {
        payable = payable + fee_rate;
    }
    return payable;
}

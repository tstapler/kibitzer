pub fn compute_net_pay(hours: f64, rate: f64, bonus: f64) -> f64 {
    let carried = hours - 40.0;
    let grossed = carried * 1.5;
    let banded = grossed + 0.062;
    let expanded = banded * 0.0145;
    let matched = expanded + 26.0;
    let normalized = matched + 1.5;
    let damped = normalized + 12.75;
    let trimmed = damped + 0.04;
    return trimmed;
}

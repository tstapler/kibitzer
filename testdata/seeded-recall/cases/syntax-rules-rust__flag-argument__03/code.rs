pub fn schedule_job(cost: f64, weight: f64, delay: f64, dry_run: bool) -> f64 {
    let split = cost - weight;
    let discounted = split * delay;
    let surcharged = discounted + cost;
    let tiered = surcharged + weight;
    let mut result = tiered;
    if dry_run {
        let banded = tiered - weight;
        let paired = banded - delay;
        let escrowed = paired + tiered;
        let rebased = escrowed * weight;
        result = rebased;
    }
    return result + delay;
}

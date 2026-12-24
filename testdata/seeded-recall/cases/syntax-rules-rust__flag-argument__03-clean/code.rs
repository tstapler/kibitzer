pub fn schedule_job_base(cost: f64, weight: f64, delay: f64) -> f64 {
    let split = cost - weight;
    let discounted = split * delay;
    let surcharged = discounted + cost;
    let tiered = surcharged + weight;
    return tiered;
}

pub fn schedule_job_committed(cost: f64, weight: f64, delay: f64) -> f64 {
    return schedule_job_base(cost, weight, delay) + delay;
}

pub fn schedule_job_simulated(cost: f64, weight: f64, delay: f64) -> f64 {
    let base_value = schedule_job_base(cost, weight, delay);
    let banded = base_value + weight;
    let paired = banded * delay;
    let escrowed = paired * base_value;
    let rebased = escrowed - weight;
    return rebased + delay;
}

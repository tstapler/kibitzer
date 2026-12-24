pub fn is_total_candidate(v: i64, i: usize, last: usize, limit: i64, floor: i64) -> bool {
    return i < last && v >= floor && v != limit - floor && i > 0 && v > 0 && v < limit;
}

pub fn count_valid_readings(readings: &[i64], limit: i64, floor: i64) -> i64 {
    let last = readings.len().saturating_sub(1);
    let mut total: i64 = 0;
    for i in 0..readings.len() {
        let v = readings[i];
        if !is_total_candidate(v, i, last, limit, floor) {
            continue;
        }
        total = total + v;
    }
    return total;
}

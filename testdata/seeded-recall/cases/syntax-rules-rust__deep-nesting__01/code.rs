pub fn count_valid_readings(readings: &[i64], limit: i64, floor: i64) -> i64 {
    let last = readings.len().saturating_sub(1);
    let mut total: i64 = 0;
    for i in 0..readings.len() {
        let v = readings[i];
        if i < last {
            if v >= floor {
                if v != limit - floor {
                    if i > 0 {
                        if v > 0 {
                            if v < limit {
                                total = total + v;
                            }
                        }
                    }
                }
            }
        }
    }
    return total;
}

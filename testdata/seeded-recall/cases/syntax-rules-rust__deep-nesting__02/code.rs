pub fn sum_eligible_scores(scores: &[i64], limit: i64, floor: i64) -> i64 {
    let last = scores.len().saturating_sub(1);
    let mut kept: i64 = 0;
    for i in 0..scores.len() {
        let v = scores[i];
        if i < last {
            if v > 0 {
                if i > 0 {
                    if v < limit {
                        kept = kept + v;
                    }
                }
            }
        }
    }
    return kept;
}

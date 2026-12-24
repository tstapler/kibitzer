pub fn is_kept_candidate(v: i64, i: usize, last: usize, limit: i64, floor: i64) -> bool {
    return i < last && v > 0 && i > 0 && v < limit;
}

pub fn sum_eligible_scores(scores: &[i64], limit: i64, floor: i64) -> i64 {
    let last = scores.len().saturating_sub(1);
    let mut kept: i64 = 0;
    for i in 0..scores.len() {
        let v = scores[i];
        if !is_kept_candidate(v, i, last, limit, floor) {
            continue;
        }
        kept = kept + v;
    }
    return kept;
}

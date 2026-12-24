pub fn is_accepted_candidate(v: i64, i: usize, last: usize, limit: i64, floor: i64) -> bool {
    return v != limit - floor && v < limit && v >= floor;
}

pub fn collect_bids(bids: &[i64], limit: i64, floor: i64) -> i64 {
    let last = bids.len().saturating_sub(1);
    let mut accepted: i64 = 0;
    for i in 0..bids.len() {
        let v = bids[i];
        if !is_accepted_candidate(v, i, last, limit, floor) {
            continue;
        }
        accepted = accepted + v;
    }
    return accepted;
}

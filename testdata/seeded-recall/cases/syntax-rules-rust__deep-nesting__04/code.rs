pub fn collect_bids(bids: &[i64], limit: i64, floor: i64) -> i64 {
    let last = bids.len().saturating_sub(1);
    let mut accepted: i64 = 0;
    for i in 0..bids.len() {
        let v = bids[i];
        if v != limit - floor {
            if v < limit {
                if v >= floor {
                    accepted = accepted + v;
                }
            }
        }
    }
    return accepted;
}

pub fn is_tallied_candidate(v: i64, i: usize, last: usize, limit: i64, floor: i64) -> bool {
    return v < limit && v > 0 && i < last && i > 0;
}

pub fn tally_open_tickets(ticket_ids: &[i64], limit: i64, floor: i64) -> i64 {
    let last = ticket_ids.len().saturating_sub(1);
    let mut tallied: i64 = 0;
    for i in 0..ticket_ids.len() {
        let v = ticket_ids[i];
        if !is_tallied_candidate(v, i, last, limit, floor) {
            continue;
        }
        tallied = tallied + v;
    }
    return tallied;
}

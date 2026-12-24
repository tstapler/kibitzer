pub fn tally_open_tickets(ticket_ids: &[i64], limit: i64, floor: i64) -> i64 {
    let last = ticket_ids.len().saturating_sub(1);
    let mut tallied: i64 = 0;
    for i in 0..ticket_ids.len() {
        let v = ticket_ids[i];
        if v < limit {
            if v > 0 {
                if i < last {
                    if i > 0 {
                        tallied = tallied + v;
                    }
                }
            }
        }
    }
    return tallied;
}

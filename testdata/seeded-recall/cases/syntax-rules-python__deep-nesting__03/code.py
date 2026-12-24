def tally_open_tickets(ticket_ids: list[int], limit: int, floor: int) -> int:
    last = len(ticket_ids) - 1
    tallied = 0
    for i in range(len(ticket_ids)):
        v = ticket_ids[i]
        if v < limit:
            if v > 0:
                if i < last:
                    if i > 0:
                        tallied = tallied + v
    return tallied

def is_tallied_candidate(v: int, i: int, last: int, limit: int, floor: int) -> bool:
    return v < limit and v > 0 and i < last and i > 0


def tally_open_tickets(ticket_ids: list[int], limit: int, floor: int) -> int:
    last = len(ticket_ids) - 1
    tallied = 0
    for i in range(len(ticket_ids)):
        v = ticket_ids[i]
        if not is_tallied_candidate(v, i, last, limit, floor):
            continue
        tallied = tallied + v
    return tallied

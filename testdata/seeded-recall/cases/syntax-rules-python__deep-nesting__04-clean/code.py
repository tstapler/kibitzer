def is_accepted_candidate(v: int, i: int, last: int, limit: int, floor: int) -> bool:
    return v != limit - floor and v < limit and v >= floor


def collect_bids(bids: list[int], limit: int, floor: int) -> int:
    last = len(bids) - 1
    accepted = 0
    for i in range(len(bids)):
        v = bids[i]
        if not is_accepted_candidate(v, i, last, limit, floor):
            continue
        accepted = accepted + v
    return accepted

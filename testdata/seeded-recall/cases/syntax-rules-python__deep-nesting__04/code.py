def collect_bids(bids: list[int], limit: int, floor: int) -> int:
    last = len(bids) - 1
    accepted = 0
    for i in range(len(bids)):
        v = bids[i]
        if v != limit - floor:
            if v < limit:
                if v >= floor:
                    accepted = accepted + v
    return accepted

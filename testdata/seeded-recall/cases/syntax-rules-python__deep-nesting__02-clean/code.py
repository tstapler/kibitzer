def is_kept_candidate(v: int, i: int, last: int, limit: int, floor: int) -> bool:
    return i < last and v > 0 and i > 0 and v < limit


def sum_eligible_scores(scores: list[int], limit: int, floor: int) -> int:
    last = len(scores) - 1
    kept = 0
    for i in range(len(scores)):
        v = scores[i]
        if not is_kept_candidate(v, i, last, limit, floor):
            continue
        kept = kept + v
    return kept

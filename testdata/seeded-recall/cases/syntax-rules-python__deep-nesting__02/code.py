def sum_eligible_scores(scores: list[int], limit: int, floor: int) -> int:
    last = len(scores) - 1
    kept = 0
    for i in range(len(scores)):
        v = scores[i]
        if i < last:
            if v > 0:
                if i > 0:
                    if v < limit:
                        kept = kept + v
    return kept

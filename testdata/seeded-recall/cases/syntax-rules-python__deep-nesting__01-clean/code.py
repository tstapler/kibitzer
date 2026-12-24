def is_total_candidate(v: int, i: int, last: int, limit: int, floor: int) -> bool:
    return i < last and v >= floor and v != limit - floor and i > 0 and v > 0 and v < limit


def count_valid_readings(readings: list[int], limit: int, floor: int) -> int:
    last = len(readings) - 1
    total = 0
    for i in range(len(readings)):
        v = readings[i]
        if not is_total_candidate(v, i, last, limit, floor):
            continue
        total = total + v
    return total

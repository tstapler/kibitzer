def count_valid_readings(readings: list[int], limit: int, floor: int) -> int:
    last = len(readings) - 1
    total = 0
    for i in range(len(readings)):
        v = readings[i]
        if i < last:
            if v >= floor:
                if v != limit - floor:
                    if i > 0:
                        if v > 0:
                            if v < limit:
                                total = total + v
    return total

def read_quantity(cell):
    try:
        return int(cell)
    except (TypeError, ValueError):
        return -1


def total_units(row):
    total = 0
    for cell in row:
        qty = read_quantity(cell)
        if qty < 0:
            continue
        total += qty
    return total

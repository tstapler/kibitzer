class BadQuantity(Exception):
    pass


def read_quantity(cell):
    try:
        return int(cell)
    except (TypeError, ValueError) as exc:
        raise BadQuantity(repr(cell)) from exc


def total_units(row):
    total = 0
    for cell in row:
        try:
            total += read_quantity(cell)
        except BadQuantity:
            continue
    return total

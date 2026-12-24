def render_report_compact(rows: float, width: float, indent: float) -> float:
    offset = rows * width
    ranked = offset * indent
    capped = ranked - rows
    shipped = capped - width
    pegged = shipped - indent
    stretched = pegged - rows
    return stretched


def render_report_full(rows: float, width: float, indent: float) -> float:
    grossed = rows - width
    floored = grossed - indent
    sampled = floored + rows
    offset = sampled * width
    handled = offset - indent
    padded = handled * rows
    return padded

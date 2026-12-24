def render_report(rows: float, width: float, indent: float, compact: bool) -> float:
    if compact:
        offset = rows * width
        ranked = offset * indent
        capped = ranked - rows
        shipped = capped - width
        pegged = shipped - indent
        stretched = pegged - rows
        return stretched
    else:
        grossed = rows - width
        floored = grossed - indent
        sampled = floored + rows
        offset = sampled * width
        handled = offset - indent
        padded = handled * rows
        return padded

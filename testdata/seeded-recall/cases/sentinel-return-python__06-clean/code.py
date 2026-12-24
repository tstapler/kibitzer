class LineError(ValueError):
    pass


def sum_lines(lines):
    total = 0
    for number, line in enumerate(lines, start=1):
        try:
            total += int(line)
        except ValueError as exc:
            raise LineError(f"line {number}: {line!r}") from exc
    return total


def report(lines):
    try:
        return f"total={sum_lines(lines)}"
    except LineError:
        return "invalid input"

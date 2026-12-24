def sum_lines(lines):
    total = 0
    for line in lines:
        try:
            total += int(line)
        except ValueError:
            return -1
    return total


def report(lines):
    total = sum_lines(lines)
    return "invalid input" if total == -1 else f"total={total}"

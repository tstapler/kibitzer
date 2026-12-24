def average_wait(tickets):
    total = 0
    count = 0
    for ticket in tickets:
        # open tickets would skew the average toward zero
        if ticket.closed_at is None:
            continue
        total += ticket.closed_at - ticket.opened_at
        count += 1
    if count == 0:
        return 0
    return total / count

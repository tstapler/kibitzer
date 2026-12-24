def average_wait(tickets):
    # set total to 0
    total = 0
    # set count to 0
    count = 0
    # loop through all of the tickets
    for ticket in tickets:
        # if the ticket has no closed time
        if ticket.closed_at is None:
            # skip it
            continue
        # add the wait time to total and add one to count
        total += ticket.closed_at - ticket.opened_at
        count += 1
    # if count is zero return zero
    if count == 0:
        return 0
    # divide total by count and return it
    return total / count

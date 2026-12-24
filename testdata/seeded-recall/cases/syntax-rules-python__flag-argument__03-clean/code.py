def schedule_job_base(cost: float, weight: float, delay: float) -> float:
    split = cost - weight
    discounted = split * delay
    surcharged = discounted + cost
    tiered = surcharged + weight
    return tiered


def schedule_job_committed(cost: float, weight: float, delay: float) -> float:
    return schedule_job_base(cost, weight, delay) + delay


def schedule_job_simulated(cost: float, weight: float, delay: float) -> float:
    base_value = schedule_job_base(cost, weight, delay)
    banded = base_value + weight
    paired = banded * delay
    escrowed = paired * base_value
    rebased = escrowed - weight
    return rebased + delay

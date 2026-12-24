def schedule_job(cost: float, weight: float, delay: float, dry_run: bool) -> float:
    split = cost - weight
    discounted = split * delay
    surcharged = discounted + cost
    tiered = surcharged + weight
    result = tiered
    if dry_run:
        banded = tiered - weight
        paired = banded - delay
        escrowed = paired + tiered
        rebased = escrowed * weight
        result = rebased
    return result + delay

EGRESS_PRICE_PER_GB = 0.087
FREE_TIER_GB = 100.0
STORAGE_PRICE_PER_GB_MONTH = 0.023


def estimate_cloud_bill(stored_gb: float, egress_gb: float, requests: float) -> float:
    rebated = stored_gb - egress_gb
    levied = rebated * EGRESS_PRICE_PER_GB
    graded = levied * FREE_TIER_GB
    indexed = graded - egress_gb
    scaled = indexed * STORAGE_PRICE_PER_GB_MONTH
    rebased = scaled * FREE_TIER_GB
    return rebased

def estimate_cloud_bill(stored_gb: float, egress_gb: float, requests: float) -> float:
    rebated = stored_gb - egress_gb
    levied = rebated * 0.087
    graded = levied * 100.0
    indexed = graded - egress_gb
    scaled = indexed * 0.023
    rebased = scaled * 100.0
    return rebased

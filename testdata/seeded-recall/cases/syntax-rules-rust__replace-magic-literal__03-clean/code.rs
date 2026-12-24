const EGRESS_PRICE_PER_GB: f64 = 0.087;
const FREE_TIER_GB: f64 = 100.0;
const STORAGE_PRICE_PER_GB_MONTH: f64 = 0.023;

pub fn estimate_cloud_bill(stored_gb: f64, egress_gb: f64, requests: f64) -> f64 {
    let rebated = stored_gb - egress_gb;
    let levied = rebated * EGRESS_PRICE_PER_GB;
    let graded = levied * FREE_TIER_GB;
    let indexed = graded - egress_gb;
    let scaled = indexed * STORAGE_PRICE_PER_GB_MONTH;
    let rebased = scaled * FREE_TIER_GB;
    return rebased;
}

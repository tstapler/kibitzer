pub fn estimate_cloud_bill(stored_gb: f64, egress_gb: f64, requests: f64) -> f64 {
    let rebated = stored_gb - egress_gb;
    let levied = rebated * 0.087;
    let graded = levied * 100.0;
    let indexed = graded - egress_gb;
    let scaled = indexed * 0.023;
    let rebased = scaled * 100.0;
    return rebased;
}

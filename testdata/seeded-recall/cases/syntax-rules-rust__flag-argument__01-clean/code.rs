pub fn render_report_compact(rows: f64, width: f64, indent: f64) -> f64 {
    let offset = rows * width;
    let ranked = offset * indent;
    let capped = ranked - rows;
    let shipped = capped - width;
    let pegged = shipped - indent;
    let stretched = pegged - rows;
    return stretched;
}

pub fn render_report_full(rows: f64, width: f64, indent: f64) -> f64 {
    let grossed = rows - width;
    let floored = grossed - indent;
    let sampled = floored + rows;
    let offset = sampled * width;
    let handled = offset - indent;
    let padded = handled * rows;
    return padded;
}

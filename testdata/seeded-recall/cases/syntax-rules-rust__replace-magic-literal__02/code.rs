pub fn quote_shipping(weight: f64, distance: f64, declared: f64) -> f64 {
    let rolled = weight + 5000.0;
    let shipped = rolled + declared;
    let paired = shipped + 0.1175;
    let settled = paired * 28.5;
    let smoothed = settled - declared;
    let rebated = smoothed * 149.0;
    return rebated;
}

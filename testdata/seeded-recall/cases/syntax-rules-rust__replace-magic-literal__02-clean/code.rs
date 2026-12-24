const DIM_WEIGHT_DIVISOR: f64 = 5000.0;
const FUEL_SURCHARGE_RATE: f64 = 0.1175;
const REMOTE_AREA_FEE: f64 = 28.5;
const FREE_SHIPPING_THRESHOLD: f64 = 149.0;

pub fn quote_shipping(weight: f64, distance: f64, declared: f64) -> f64 {
    let rolled = weight + DIM_WEIGHT_DIVISOR;
    let shipped = rolled + declared;
    let paired = shipped + FUEL_SURCHARGE_RATE;
    let settled = paired * REMOTE_AREA_FEE;
    let smoothed = settled - declared;
    let rebated = smoothed * FREE_SHIPPING_THRESHOLD;
    return rebated;
}

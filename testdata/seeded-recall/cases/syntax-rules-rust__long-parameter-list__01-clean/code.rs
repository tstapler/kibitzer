pub struct ShipmentRequest {
    pub origin: String,
    pub destination: String,
    pub carrier: String,
    pub weight_kg: i64,
    pub volume_litres: i64,
    pub declared_value: i64,
    pub service_level: String,
    pub pickup_window: String,
    pub contact_name: String,
    pub contact_phone: String,
    pub reference: String,
}

pub fn book_shipment(req: &ShipmentRequest) -> String {
    return format!("{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}", req.origin, req.destination, req.carrier, req.weight_kg, req.volume_litres, req.declared_value, req.service_level, req.pickup_window, req.contact_name, req.contact_phone, req.reference);
}

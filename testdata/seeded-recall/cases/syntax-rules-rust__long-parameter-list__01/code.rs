pub fn book_shipment(origin: &str, destination: &str, carrier: &str, weight_kg: i64, volume_litres: i64, declared_value: i64, service_level: &str, pickup_window: &str, contact_name: &str, contact_phone: &str, reference: &str) -> String {
    return format!("{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}", origin, destination, carrier, weight_kg, volume_litres, declared_value, service_level, pickup_window, contact_name, contact_phone, reference);
}

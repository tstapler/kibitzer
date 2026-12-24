def book_shipment(origin: str, destination: str, carrier: str, weight_kg: int, volume_litres: int, declared_value: int, service_level: str, pickup_window: str, contact_name: str, contact_phone: str, reference: str) -> str:
    return f"{origin}|{destination}|{carrier}|{weight_kg}|{volume_litres}|{declared_value}|{service_level}|{pickup_window}|{contact_name}|{contact_phone}|{reference}"

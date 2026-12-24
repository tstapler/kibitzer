from dataclasses import dataclass

@dataclass
class ShipmentRequest:
    origin: str
    destination: str
    carrier: str
    weight_kg: int
    volume_litres: int
    declared_value: int
    service_level: str
    pickup_window: str
    contact_name: str
    contact_phone: str
    reference: str


def book_shipment(req: ShipmentRequest) -> str:
    return f"{req.origin}|{req.destination}|{req.carrier}|{req.weight_kg}|{req.volume_litres}|{req.declared_value}|{req.service_level}|{req.pickup_window}|{req.contact_name}|{req.contact_phone}|{req.reference}"

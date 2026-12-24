export interface ShipmentRequest {
  origin: string;
  destination: string;
  carrier: string;
  weightKg: number;
  volumeLitres: number;
  declaredValue: number;
  serviceLevel: string;
  pickupWindow: string;
  contactName: string;
  contactPhone: string;
  reference: string;
}

export function bookShipment(req: ShipmentRequest): string {
  return `${req.origin}|${req.destination}|${req.carrier}|${req.weightKg}|${req.volumeLitres}|${req.declaredValue}|${req.serviceLevel}|${req.pickupWindow}|${req.contactName}|${req.contactPhone}|${req.reference}`;
}

export function bookShipment(origin: string, destination: string, carrier: string, weightKg: number, volumeLitres: number, declaredValue: number, serviceLevel: string, pickupWindow: string, contactName: string, contactPhone: string, reference: string): string {
  return `${origin}|${destination}|${carrier}|${weightKg}|${volumeLitres}|${declaredValue}|${serviceLevel}|${pickupWindow}|${contactName}|${contactPhone}|${reference}`;
}

final class Booking {

    record ShipmentRequest(String origin, String destination, String carrier, int weightKg, int volumeLitres, int declaredValue, String serviceLevel, String pickupWindow, String contactName, String contactPhone, String reference) {}

    static String bookShipment(ShipmentRequest req) {
        return req.origin() + "|" + req.destination() + "|" + req.carrier() + "|" + req.weightKg() + "|" + req.volumeLitres() + "|" + req.declaredValue() + "|" + req.serviceLevel() + "|" + req.pickupWindow() + "|" + req.contactName() + "|" + req.contactPhone() + "|" + req.reference();
    }
}

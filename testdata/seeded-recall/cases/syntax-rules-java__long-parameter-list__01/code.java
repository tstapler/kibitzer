final class Booking {

    static String bookShipment(String origin, String destination, String carrier, int weightKg, int volumeLitres, int declaredValue, String serviceLevel, String pickupWindow, String contactName, String contactPhone, String reference) {
        return origin + "|" + destination + "|" + carrier + "|" + weightKg + "|" + volumeLitres + "|" + declaredValue + "|" + serviceLevel + "|" + pickupWindow + "|" + contactName + "|" + contactPhone + "|" + reference;
    }
}

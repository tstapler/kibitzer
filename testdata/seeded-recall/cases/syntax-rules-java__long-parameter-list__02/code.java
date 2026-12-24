final class Booking {

    static String createInvoice(String customerId, String currency, int amountCents, int taxCents, int dueDays, String purchaseOrder, String billingEmail, String memo) {
        return customerId + "|" + currency + "|" + amountCents + "|" + taxCents + "|" + dueDays + "|" + purchaseOrder + "|" + billingEmail + "|" + memo;
    }
}

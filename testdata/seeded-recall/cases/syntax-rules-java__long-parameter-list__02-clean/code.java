final class Booking {

    record InvoiceDraft(String customerId, String currency, int amountCents, int taxCents, int dueDays, String purchaseOrder, String billingEmail, String memo) {}

    static String createInvoice(InvoiceDraft req) {
        return req.customerId() + "|" + req.currency() + "|" + req.amountCents() + "|" + req.taxCents() + "|" + req.dueDays() + "|" + req.purchaseOrder() + "|" + req.billingEmail() + "|" + req.memo();
    }
}

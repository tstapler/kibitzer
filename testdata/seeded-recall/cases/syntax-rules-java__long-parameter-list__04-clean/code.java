final class Booking {

    record AccountForm(String username, String email, String displayName, String locale, String plan, String referrer) {}

    static String registerAccount(AccountForm req) {
        return req.username() + "|" + req.email() + "|" + req.displayName() + "|" + req.locale() + "|" + req.plan() + "|" + req.referrer();
    }
}

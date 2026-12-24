final class Booking {

    static String registerAccount(String username, String email, String displayName, String locale, String plan, String referrer) {
        return username + "|" + email + "|" + displayName + "|" + locale + "|" + plan + "|" + referrer;
    }
}

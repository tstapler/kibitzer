public class AgeValidator {
    public static int parseAge(String text) {
        try {
            int age = Integer.parseInt(text.trim());
            if (age < 0) {
                throw new IllegalArgumentException("negative age");
            }
            return age;
        } catch (NumberFormatException nfe) {
            throw new IllegalArgumentException("invalid age '" + text + "'", nfe);
        }
    }
}

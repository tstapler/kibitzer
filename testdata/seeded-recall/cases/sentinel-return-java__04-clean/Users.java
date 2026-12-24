import java.sql.Connection;
import java.sql.PreparedStatement;
import java.sql.ResultSet;
import java.sql.SQLException;

final class Users {
    record User(String name, String email) {}

    static final class UserLookupException extends Exception {
        UserLookupException(long id, Throwable cause) {
            super("lookup of user " + id + " failed", cause);
        }
    }

    static User findUser(Connection conn, long id) throws UserLookupException {
        try (PreparedStatement ps = conn.prepareStatement("select name, email from users where id = ?")) {
            ps.setLong(1, id);
            try (ResultSet rs = ps.executeQuery()) {
                rs.next();
                return new User(rs.getString(1), rs.getString(2));
            }
        } catch (SQLException e) {
            throw new UserLookupException(id, e);
        }
    }

    static String greeting(Connection conn, long id) {
        try {
            return "Hello, " + findUser(conn, id).name();
        } catch (UserLookupException e) {
            return "Hello, stranger";
        }
    }
}

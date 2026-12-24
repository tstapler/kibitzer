import java.sql.Connection;
import java.sql.PreparedStatement;
import java.sql.ResultSet;
import java.sql.SQLException;

final class Users {
    record User(String name, String email) {}

    static User findUser(Connection conn, long id) {
        try (PreparedStatement ps = conn.prepareStatement("select name, email from users where id = ?")) {
            ps.setLong(1, id);
            try (ResultSet rs = ps.executeQuery()) {
                rs.next();
                return new User(rs.getString(1), rs.getString(2));
            }
        } catch (SQLException e) {
            System.err.println("lookup of user " + id + " failed: " + e.getMessage());
            return null;
        }
    }

    static String greeting(Connection conn, long id) {
        User user = findUser(conn, id);
        return user == null ? "Hello, stranger" : "Hello, " + user.name();
    }
}

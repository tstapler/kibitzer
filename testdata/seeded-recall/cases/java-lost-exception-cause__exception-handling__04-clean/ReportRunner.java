import java.sql.Connection;
import java.sql.SQLException;
import java.sql.Statement;

public class ReportRunner {
    private final Connection conn;

    public ReportRunner(Connection conn) {
        this.conn = conn;
    }

    public int refreshView(String view) {
        try (Statement st = conn.createStatement()) {
            return st.executeUpdate("REFRESH MATERIALIZED VIEW " + view);
        } catch (SQLException e) {
            throw new RuntimeException("refresh of " + view + " failed (state " + e.getSQLState() + ")", e);
        }
    }
}

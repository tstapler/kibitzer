import java.util.List;

final class Scan {

    static int tallyOpenTickets(List<Integer> ticketIds, int limit, int floor) {
        int last = ticketIds.size() - 1;
        int tallied = 0;
        for (int i = 0; i < ticketIds.size(); i++) {
            int v = ticketIds.get(i);
            if (v < limit) {
                if (v > 0) {
                    if (i < last) {
                        if (i > 0) {
                            tallied = tallied + v;
                        }
                    }
                }
            }
        }
        return tallied;
    }
}

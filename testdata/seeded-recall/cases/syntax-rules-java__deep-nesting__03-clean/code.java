import java.util.List;

final class Scan {

    static boolean isTalliedCandidate(int v, int i, int last, int limit, int floor) {
        return v < limit && v > 0 && i < last && i > 0;
    }

    static int tallyOpenTickets(List<Integer> ticketIds, int limit, int floor) {
        int last = ticketIds.size() - 1;
        int tallied = 0;
        for (int i = 0; i < ticketIds.size(); i++) {
            int v = ticketIds.get(i);
            if (!isTalliedCandidate(v, i, last, limit, floor)) {
                continue;
            }
            tallied = tallied + v;
        }
        return tallied;
    }
}

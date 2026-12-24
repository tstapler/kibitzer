import java.util.List;

final class Scan {

    static boolean isAcceptedCandidate(int v, int i, int last, int limit, int floor) {
        return v != limit - floor && v < limit && v >= floor;
    }

    static int collectBids(List<Integer> bids, int limit, int floor) {
        int last = bids.size() - 1;
        int accepted = 0;
        for (int i = 0; i < bids.size(); i++) {
            int v = bids.get(i);
            if (!isAcceptedCandidate(v, i, last, limit, floor)) {
                continue;
            }
            accepted = accepted + v;
        }
        return accepted;
    }
}

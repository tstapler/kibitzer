import java.util.List;

final class Scan {

    static int collectBids(List<Integer> bids, int limit, int floor) {
        int last = bids.size() - 1;
        int accepted = 0;
        for (int i = 0; i < bids.size(); i++) {
            int v = bids.get(i);
            if (v != limit - floor) {
                if (v < limit) {
                    if (v >= floor) {
                        accepted = accepted + v;
                    }
                }
            }
        }
        return accepted;
    }
}

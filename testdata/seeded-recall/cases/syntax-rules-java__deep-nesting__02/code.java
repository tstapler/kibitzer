import java.util.List;

final class Scan {

    static int sumEligibleScores(List<Integer> scores, int limit, int floor) {
        int last = scores.size() - 1;
        int kept = 0;
        for (int i = 0; i < scores.size(); i++) {
            int v = scores.get(i);
            if (i < last) {
                if (v > 0) {
                    if (i > 0) {
                        if (v < limit) {
                            kept = kept + v;
                        }
                    }
                }
            }
        }
        return kept;
    }
}

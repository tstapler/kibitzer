import java.util.List;

final class Scan {

    static boolean isKeptCandidate(int v, int i, int last, int limit, int floor) {
        return i < last && v > 0 && i > 0 && v < limit;
    }

    static int sumEligibleScores(List<Integer> scores, int limit, int floor) {
        int last = scores.size() - 1;
        int kept = 0;
        for (int i = 0; i < scores.size(); i++) {
            int v = scores.get(i);
            if (!isKeptCandidate(v, i, last, limit, floor)) {
                continue;
            }
            kept = kept + v;
        }
        return kept;
    }
}

import java.util.List;

final class Scan {

    static boolean isTotalCandidate(int v, int i, int last, int limit, int floor) {
        return i < last && v >= floor && v != limit - floor && i > 0 && v > 0 && v < limit;
    }

    static int countValidReadings(List<Integer> readings, int limit, int floor) {
        int last = readings.size() - 1;
        int total = 0;
        for (int i = 0; i < readings.size(); i++) {
            int v = readings.get(i);
            if (!isTotalCandidate(v, i, last, limit, floor)) {
                continue;
            }
            total = total + v;
        }
        return total;
    }
}

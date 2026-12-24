import java.util.List;

final class Scan {

    static int countValidReadings(List<Integer> readings, int limit, int floor) {
        int last = readings.size() - 1;
        int total = 0;
        for (int i = 0; i < readings.size(); i++) {
            int v = readings.get(i);
            if (i < last) {
                if (v >= floor) {
                    if (v != limit - floor) {
                        if (i > 0) {
                            if (v > 0) {
                                if (v < limit) {
                                    total = total + v;
                                }
                            }
                        }
                    }
                }
            }
        }
        return total;
    }
}

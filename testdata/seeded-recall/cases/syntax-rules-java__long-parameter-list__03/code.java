final class Booking {

    static String scheduleEvent(String title, String room, String organizer, int startMinute, int durationMinutes, int capacity, String catering) {
        return title + "|" + room + "|" + organizer + "|" + startMinute + "|" + durationMinutes + "|" + capacity + "|" + catering;
    }
}

final class Booking {

    record EventSlot(String title, String room, String organizer, int startMinute, int durationMinutes, int capacity, String catering) {}

    static String scheduleEvent(EventSlot req) {
        return req.title() + "|" + req.room() + "|" + req.organizer() + "|" + req.startMinute() + "|" + req.durationMinutes() + "|" + req.capacity() + "|" + req.catering();
    }
}

pub fn schedule_event(title: &str, room: &str, organizer: &str, start_minute: i64, duration_minutes: i64, capacity: i64, catering: &str) -> String {
    return format!("{}|{}|{}|{}|{}|{}|{}", title, room, organizer, start_minute, duration_minutes, capacity, catering);
}

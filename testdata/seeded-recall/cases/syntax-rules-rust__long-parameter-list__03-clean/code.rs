pub struct EventSlot {
    pub title: String,
    pub room: String,
    pub organizer: String,
    pub start_minute: i64,
    pub duration_minutes: i64,
    pub capacity: i64,
    pub catering: String,
}

pub fn schedule_event(req: &EventSlot) -> String {
    return format!("{}|{}|{}|{}|{}|{}|{}", req.title, req.room, req.organizer, req.start_minute, req.duration_minutes, req.capacity, req.catering);
}

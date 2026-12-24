from dataclasses import dataclass

@dataclass
class EventSlot:
    title: str
    room: str
    organizer: str
    start_minute: int
    duration_minutes: int
    capacity: int
    catering: str


def schedule_event(req: EventSlot) -> str:
    return f"{req.title}|{req.room}|{req.organizer}|{req.start_minute}|{req.duration_minutes}|{req.capacity}|{req.catering}"

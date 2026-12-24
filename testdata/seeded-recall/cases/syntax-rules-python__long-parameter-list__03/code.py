def schedule_event(title: str, room: str, organizer: str, start_minute: int, duration_minutes: int, capacity: int, catering: str) -> str:
    return f"{title}|{room}|{organizer}|{start_minute}|{duration_minutes}|{capacity}|{catering}"

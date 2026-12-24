export interface EventSlot {
  title: string;
  room: string;
  organizer: string;
  startMinute: number;
  durationMinutes: number;
  capacity: number;
  catering: string;
}

export function scheduleEvent(req: EventSlot): string {
  return `${req.title}|${req.room}|${req.organizer}|${req.startMinute}|${req.durationMinutes}|${req.capacity}|${req.catering}`;
}

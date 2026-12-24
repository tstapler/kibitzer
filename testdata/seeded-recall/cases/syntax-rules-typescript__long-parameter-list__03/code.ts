export function scheduleEvent(title: string, room: string, organizer: string, startMinute: number, durationMinutes: number, capacity: number, catering: string): string {
  return `${title}|${room}|${organizer}|${startMinute}|${durationMinutes}|${capacity}|${catering}`;
}

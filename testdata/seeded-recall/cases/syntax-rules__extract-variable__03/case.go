package booking

import "time"

type Request struct {
	Start, End time.Time
	Guests     int
	Member     bool
}

// CanAutoApprove decides whether a room request needs no human review.
func CanAutoApprove(r Request, capacity int) bool {
	if r.End.Sub(r.Start) <= 4*time.Hour && r.Guests <= capacity-2 && (r.Member || r.Guests <= 4) && r.Start.Hour() >= 8 && r.End.Hour() <= 20 {
		return true
	}
	return false
}

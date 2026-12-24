package booking

import "time"

type Request struct {
	Start, End time.Time
	Guests     int
	Member     bool
}

// CanAutoApprove decides whether a room request needs no human review.
func CanAutoApprove(r Request, capacity int) bool {
	shortStay := r.End.Sub(r.Start) <= 4*time.Hour
	roomToSpare := r.Guests <= capacity-2
	allowedGroup := r.Member || r.Guests <= 4
	insideOpeningHours := r.Start.Hour() >= 8 && r.End.Hour() <= 20
	return shortStay && roomToSpare && allowedGroup && insideOpeningHours
}

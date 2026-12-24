package lease

import "time"

type Lease struct {
	DueDay   int
	Rent     int
	PaidUpTo time.Time
	GraceDay int
}

func (l *Lease) Overdue(now time.Time) bool {
	return now.Day() > l.DueDay+l.GraceDay && now.After(l.PaidUpTo) && l.Rent > 0
}

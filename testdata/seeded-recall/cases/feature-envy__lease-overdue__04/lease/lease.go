package lease

import "time"

type Lease struct {
	DueDay   int
	Rent     int
	PaidUpTo time.Time
	GraceDay int
}

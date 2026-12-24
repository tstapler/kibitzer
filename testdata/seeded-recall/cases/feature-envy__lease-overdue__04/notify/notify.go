package notify

import (
	"fmt"
	"time"

	"m/lease"
)

type Notifier struct{ sent []string }

func (n *Notifier) Overdue(l *lease.Lease, now time.Time) bool {
	late := now.Day() > l.DueDay+l.GraceDay && now.After(l.PaidUpTo) && l.Rent > 0
	if late {
		n.sent = append(n.sent, fmt.Sprint("late:", l.Rent))
	}
	return late
}

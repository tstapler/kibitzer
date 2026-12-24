package notify

import (
	"fmt"
	"time"

	"m/lease"
)

type Notifier struct{ sent []string }

func (n *Notifier) Overdue(l *lease.Lease, now time.Time) bool {
	late := l.Overdue(now)
	if late {
		n.sent = append(n.sent, fmt.Sprint("late:", l.Rent))
	}
	return late
}

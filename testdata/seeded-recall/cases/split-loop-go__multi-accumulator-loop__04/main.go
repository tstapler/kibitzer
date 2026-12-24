package billing

import "time"

type Invoice struct {
	ID      string
	Due     time.Time
	Balance int64
	Paid    bool
}

func Review(invs []Invoice, now time.Time) (overdue []string, outstanding int64) {
	for _, inv := range invs {
		if !inv.Paid && inv.Due.Before(now) {
			overdue = append(overdue, inv.ID)
		}
		outstanding += inv.Balance
	}
	return overdue, outstanding
}

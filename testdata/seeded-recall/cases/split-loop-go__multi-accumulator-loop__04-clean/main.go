package billing

import "time"

type Invoice struct {
	ID      string
	Due     time.Time
	Balance int64
	Paid    bool
}

func Overdue(invs []Invoice, now time.Time) []string {
	var ids []string
	for _, inv := range invs {
		if !inv.Paid && inv.Due.Before(now) {
			ids = append(ids, inv.ID)
		}
	}
	return ids
}

func Outstanding(invs []Invoice) int64 {
	var sum int64
	for _, inv := range invs {
		sum += inv.Balance
	}
	return sum
}

func Review(invs []Invoice, now time.Time) ([]string, int64) {
	return Overdue(invs, now), Outstanding(invs)
}

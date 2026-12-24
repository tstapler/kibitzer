package ledger

import "time"

type Account struct {
	BalanceCents int64
	OverdrawnAt  time.Time
}

// Fee computes the overdraft fee in cents owed at time now.
func Fee(a Account, now time.Time) int64 {
	if a.BalanceCents >= 0 {
		return 0
	}
	overdue := now.Sub(a.OverdrawnAt)
	if overdue < 0 {
		return 0
	}
	days := int64(overdue.Hours() / 24)
	if days <= 3 {
		return 0
	}
	debt := -a.BalanceCents
	return int64(float64(debt) * 0.0275 * float64(days-3))
}

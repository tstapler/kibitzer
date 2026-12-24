package ledger

import "time"

const (
	graceDays    = 3
	dailyFeeRate = 0.0275
	hoursPerDay  = 24
)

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
	days := int64(overdue.Hours() / hoursPerDay)
	if days <= graceDays {
		return 0
	}
	debt := -a.BalanceCents
	return int64(float64(debt) * dailyFeeRate * float64(days-graceDays))
}

package refunds

import "time"

type Purchase struct {
	At      time.Time
	Digital bool
	Opened  bool
	Final   bool
	Price   int
}

// RefundCents returns how much may be refunded.
func RefundCents(p Purchase, now time.Time) int {
	if p.Final {
		return 0
	}
	if now.Sub(p.At) > 30*24*time.Hour {
		return 0
	}
	if p.Digital && p.Opened {
		return 0
	}
	if p.Opened {
		return p.Price * 80 / 100
	}
	return p.Price
}

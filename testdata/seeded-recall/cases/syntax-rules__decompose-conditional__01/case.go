package pricing

import "time"

type Item struct {
	BaseCents int
	Qty       int
}

// Charge computes the price for an item on the given date.
func Charge(it Item, d time.Time) int {
	var total int
	if d.Month() >= time.June && d.Month() <= time.August || d.Month() == time.December && d.Day() >= 15 {
		total = it.BaseCents * it.Qty
		total = total + total*20/100
		if it.Qty > 10 {
			total -= it.BaseCents * (it.Qty - 10) / 4
		}
		total += 250
	} else {
		total = it.BaseCents * it.Qty
		total = total - total*5/100
		if it.Qty > 20 {
			total -= it.BaseCents * (it.Qty - 20) / 2
		}
		total += 100
	}
	return total
}

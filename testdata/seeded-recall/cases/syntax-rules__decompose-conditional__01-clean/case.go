package pricing

import "time"

type Item struct {
	BaseCents int
	Qty       int
}

func isPeakSeason(d time.Time) bool {
	summer := d.Month() >= time.June && d.Month() <= time.August
	holidays := d.Month() == time.December && d.Day() >= 15
	return summer || holidays
}

func peakCharge(it Item) int {
	total := it.BaseCents * it.Qty
	total = total + total*20/100
	if it.Qty > 10 {
		total -= it.BaseCents * (it.Qty - 10) / 4
	}
	return total + 250
}

func offPeakCharge(it Item) int {
	total := it.BaseCents * it.Qty
	total = total - total*5/100
	if it.Qty > 20 {
		total -= it.BaseCents * (it.Qty - 20) / 2
	}
	return total + 100
}

// Charge computes the price for an item on the given date.
func Charge(it Item, d time.Time) int {
	if isPeakSeason(d) {
		return peakCharge(it)
	}
	return offPeakCharge(it)
}

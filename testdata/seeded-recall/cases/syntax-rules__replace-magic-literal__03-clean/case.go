package orders

const (
	bulkThresholdCents   = 50000
	bulkPercentPaid      = 90
	mediumThresholdCents = 20000
	mediumPercentPaid    = 95
	loyaltyMinYears      = 3
	loyaltyCreditCents   = 1500
	taxPercent           = 8
)

type Line struct {
	UnitCents int
	Qty       int
}

// Total returns the amount due in cents including tax.
func Total(lines []Line, loyaltyYears int) int {
	subtotal := 0
	for _, l := range lines {
		subtotal += l.UnitCents * l.Qty
	}
	if subtotal > bulkThresholdCents {
		subtotal = subtotal * bulkPercentPaid / 100
	} else if subtotal > mediumThresholdCents {
		subtotal = subtotal * mediumPercentPaid / 100
	}
	if loyaltyYears >= loyaltyMinYears {
		subtotal -= loyaltyCreditCents
	}
	if subtotal < 0 {
		subtotal = 0
	}
	return subtotal + subtotal*taxPercent/100
}

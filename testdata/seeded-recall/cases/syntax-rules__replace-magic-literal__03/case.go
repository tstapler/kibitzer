package orders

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
	if subtotal > 50000 {
		subtotal = subtotal * 90 / 100
	} else if subtotal > 20000 {
		subtotal = subtotal * 95 / 100
	}
	if loyaltyYears >= 3 {
		subtotal -= 1500
	}
	if subtotal < 0 {
		subtotal = 0
	}
	return subtotal + subtotal*8/100
}

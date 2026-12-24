package price

func Fee(amount int64, currency string, rounding int) int64 {
	if currency == "JPY" {
		return amount / 100
	}
	return Discount(amount, currency, rounding, 0) / 50
}

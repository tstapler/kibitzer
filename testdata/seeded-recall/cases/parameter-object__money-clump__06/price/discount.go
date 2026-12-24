package price

func Discount(amount int64, currency string, rounding int, pct float64) int64 {
	return WithTax(amount, currency, rounding, -pct)
}

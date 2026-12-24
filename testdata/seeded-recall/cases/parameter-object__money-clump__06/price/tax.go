package price

func WithTax(amount int64, currency string, rounding int, rate float64) int64 {
	v := float64(amount) * (1 + rate)
	return int64(v) / int64(rounding) * int64(rounding)
}

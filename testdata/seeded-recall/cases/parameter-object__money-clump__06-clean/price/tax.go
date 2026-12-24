package price

type Money struct {
	Amount   int64
	Currency string
	Rounding int
}

func WithTax(m Money, rate float64) int64 {
	v := float64(m.Amount) * (1 + rate)
	return int64(v) / int64(m.Rounding) * int64(m.Rounding)
}

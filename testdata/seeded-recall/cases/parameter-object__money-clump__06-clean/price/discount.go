package price

func Discount(m Money, pct float64) int64 { return WithTax(m, -pct) }

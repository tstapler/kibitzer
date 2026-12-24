package price

func Fee(m Money) int64 {
	if m.Currency == "JPY" {
		return m.Amount / 100
	}
	return Discount(m, 0) / 50
}

package tax

func VAT(net int, rate float64) int {
	return int(float64(net) * rate)
}

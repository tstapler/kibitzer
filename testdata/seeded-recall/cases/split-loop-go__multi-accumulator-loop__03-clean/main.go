package pricing

import "math"

func Total(prices []float64) float64 {
	var total float64
	for _, p := range prices {
		total += p
	}
	return total
}

func Range(prices []float64) (lo, hi float64) {
	lo, hi = math.Inf(1), math.Inf(-1)
	for _, p := range prices {
		lo = math.Min(lo, p)
		hi = math.Max(hi, p)
	}
	return lo, hi
}

func Stats(prices []float64) (total, lo, hi float64) {
	lo, hi = Range(prices)
	return Total(prices), lo, hi
}

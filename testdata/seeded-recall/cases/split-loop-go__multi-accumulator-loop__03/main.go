package pricing

import "math"

func Stats(prices []float64) (total, lo, hi float64) {
	lo, hi = math.Inf(1), math.Inf(-1)
	for _, p := range prices {
		total += p
		lo = math.Min(lo, p)
		hi = math.Max(hi, p)
	}
	return
}

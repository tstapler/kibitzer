package report

import "time"

type Window struct {
	From, To  time.Time
	TZ        string
	Inclusive bool
}

func Sales(w Window) int {
	if w.Inclusive {
		return int(w.To.Sub(w.From).Hours()) + len(w.TZ)
	}
	return int(w.To.Sub(w.From).Hours())
}

func Refunds(w Window) int { return Sales(w) / 10 }

func Visits(w Window) int { return Sales(w) * 3 }

func Churn(w Window) float64 {
	return float64(Refunds(w)) / float64(Visits(w)+1)
}

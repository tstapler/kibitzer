package report

import "time"

func Sales(from, to time.Time, tz string, inclusive bool) int {
	if inclusive {
		return int(to.Sub(from).Hours()) + len(tz)
	}
	return int(to.Sub(from).Hours())
}

func Refunds(from, to time.Time, tz string, inclusive bool) int {
	return Sales(from, to, tz, inclusive) / 10
}

func Visits(from, to time.Time, tz string, inclusive bool) int {
	return Sales(from, to, tz, inclusive) * 3
}

func Churn(from, to time.Time, tz string, inclusive bool) float64 {
	return float64(Refunds(from, to, tz, inclusive)) / float64(Visits(from, to, tz, inclusive)+1)
}

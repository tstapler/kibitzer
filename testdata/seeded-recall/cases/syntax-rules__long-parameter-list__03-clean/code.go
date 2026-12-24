package loans

import "math"

type LoanTerms struct {
	Principal, AnnualRate float64
	Years                 int
	DownPayment, Fees     float64
	Insurance             float64
}

func (t LoanTerms) MonthlyPayment() float64 {
	loan := t.Principal - t.DownPayment + t.Fees
	r := t.AnnualRate / 12
	n := float64(t.Years * 12)
	return loan*r/(1-math.Pow(1+r, -n)) + t.Insurance/12
}

func RoundUpCents(v float64) float64 { return math.Ceil(v*100) / 100 }

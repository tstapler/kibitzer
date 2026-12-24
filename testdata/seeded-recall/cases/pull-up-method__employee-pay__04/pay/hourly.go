package pay

type Hourly struct {
	Worker
	Rate  float64
	Hours float64
}

func (h *Hourly) TaxWithheld(gross float64) float64 { return gross * h.TaxRate }
func (h *Hourly) Gross() float64                    { return h.Rate * h.Hours }

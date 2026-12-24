package pay

type Hourly struct {
	Worker
	Rate  float64
	Hours float64
}

func (h *Hourly) Gross() float64 { return h.Rate * h.Hours }

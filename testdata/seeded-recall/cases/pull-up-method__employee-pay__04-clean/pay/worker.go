package pay

type Worker struct {
	Name    string
	TaxRate float64
}

func (w *Worker) TaxWithheld(gross float64) float64 { return gross * w.TaxRate }

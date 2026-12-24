package pay

type Salaried struct {
	Worker
	Annual float64
}

func (s *Salaried) TaxWithheld(gross float64) float64 { return gross * s.TaxRate }
func (s *Salaried) Gross() float64                    { return s.Annual / 12 }

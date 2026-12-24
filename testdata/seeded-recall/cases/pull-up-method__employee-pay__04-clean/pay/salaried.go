package pay

type Salaried struct {
	Worker
	Annual float64
}

func (s *Salaried) Gross() float64 { return s.Annual / 12 }

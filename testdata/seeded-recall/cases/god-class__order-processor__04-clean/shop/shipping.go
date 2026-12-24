package shop

type Shipping struct {
	shipRates map[string]float64
	carrier   string
}

func (s *Shipping) Cost(zone string) float64 { return s.shipRates[zone] }
func (s *Shipping) SetCarrier(c string)      { s.carrier = c }
func (s *Shipping) Label(zone string) string { return s.carrier + ":" + zone }

package travel

type Ticket struct{ Base float64 }

func (t *Ticket) Fare() float64                  { return t.Base }
func (t *Ticket) Surcharge(fuel float64) float64 { return t.Base * fuel / 100 }

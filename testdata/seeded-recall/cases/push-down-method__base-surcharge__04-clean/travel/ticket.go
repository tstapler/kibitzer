package travel

type Ticket struct{ Base float64 }

func (t *Ticket) Fare() float64 { return t.Base }

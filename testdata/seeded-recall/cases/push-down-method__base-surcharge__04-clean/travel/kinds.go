package travel

type Flight struct{ Ticket }
type Train struct{ Ticket }
type Bus struct{ Ticket }

func (f *Flight) Surcharge(fuel float64) float64 { return f.Base * fuel / 100 }

func FlightCost(f *Flight) float64    { return f.Fare() + f.Surcharge(12) }
func Ground(t *Train, b *Bus) float64 { return t.Fare() + b.Fare() }

package tax

type US struct{ Region }

func (US) Rate() float64    { return 0.07 }
func (US) Currency() string { return "USD" }

type EU struct{ Region }

func (EU) Rate() float64    { return 0.21 }
func (EU) Currency() string { return "EUR" }

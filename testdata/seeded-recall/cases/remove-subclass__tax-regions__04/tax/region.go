package tax

type Region struct{ Code string }

func (Region) Rate() float64    { return 0 }
func (Region) Currency() string { return "" }

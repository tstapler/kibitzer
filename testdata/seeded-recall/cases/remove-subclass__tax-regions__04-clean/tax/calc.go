package tax

func Gross(r Region, net float64) float64 { return net * (1 + r.Rate) }

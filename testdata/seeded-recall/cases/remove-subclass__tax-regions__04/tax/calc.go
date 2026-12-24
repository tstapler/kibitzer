package tax

func Gross(r interface{ Rate() float64 }, net float64) float64 { return net * (1 + r.Rate()) }

package tax

type Region struct {
	Code string
	Rate float64
	Cur  string
}

var (
	US = Region{"US", 0.07, "USD"}
	EU = Region{"EU", 0.21, "EUR"}
)

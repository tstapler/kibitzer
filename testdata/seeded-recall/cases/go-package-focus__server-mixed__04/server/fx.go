package server

var rates = map[string]float64{"EUR": 1.08, "GBP": 1.27}

func ToUSD(cur string, amt float64) float64 { return amt * rates[cur] }

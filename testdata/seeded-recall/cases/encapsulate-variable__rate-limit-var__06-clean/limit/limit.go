package limit

var maxRPS = 100

func SetMaxRPS(n int)    { maxRPS = n }
func Allow(cur int) bool { return cur < maxRPS }

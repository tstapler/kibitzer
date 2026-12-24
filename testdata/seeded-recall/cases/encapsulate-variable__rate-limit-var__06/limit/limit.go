package limit

var MaxRPS = 100

func Allow(cur int) bool { return cur < MaxRPS }

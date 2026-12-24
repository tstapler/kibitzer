package tune

import "m/limit"

func Throttle() { limit.MaxRPS = 10 }

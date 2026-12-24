package tune

import "m/limit"

func Throttle() { limit.SetMaxRPS(10) }

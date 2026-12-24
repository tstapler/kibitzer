package sched

import (
	"time"

	"m/clock"
)

func Due(c *clock.Clock, at time.Time) bool { return !c.Now().Before(at) }

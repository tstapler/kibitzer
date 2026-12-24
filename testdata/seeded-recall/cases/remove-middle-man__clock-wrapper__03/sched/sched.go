package sched

import (
	"time"

	"m/clock"
)

type Scheduler struct{ c *clock.Clock }

func (s *Scheduler) Now() time.Time          { return s.c.Now() }
func (s *Scheduler) Advance(d time.Duration) { s.c.Advance(d) }
func (s *Scheduler) Reset()                  { s.c.Reset() }
func (s *Scheduler) Offset() time.Duration   { return s.c.Offset() }
func (s *Scheduler) Due(at time.Time) bool   { return !s.c.Now().Before(at) }

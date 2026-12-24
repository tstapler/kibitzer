package sched

import "time"

type HTTPTask struct{ Task }
type LocalTask struct{ Task }
type Cron struct{ Task }

func (h *HTTPTask) Backoff(n int) time.Duration { return time.Duration(n*n) * time.Second }

func Wait(h *HTTPTask, n int) time.Duration { return h.Backoff(n) }
func Names(l *LocalTask, c *Cron) string    { return l.Label() + c.Label() }

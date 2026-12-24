package hr

import "time"

type Employee struct {
	Name     string
	hireDate time.Time
}

func (e *Employee) Tenure(now time.Time) time.Duration { return now.Sub(e.hireDate) }

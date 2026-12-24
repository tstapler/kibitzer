package hr

import "time"

func FromRow(name string, hired time.Time) *Employee {
	e := &Employee{Name: name}
	e.SetHireDate(hired)
	return e
}

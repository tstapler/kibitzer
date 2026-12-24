package hr

import "time"

func FromRow(name string, hired time.Time) *Employee {
	return &Employee{Name: name, hireDate: hired}
}

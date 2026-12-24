package order

import "time"

func Build(items ...string) *Order {
	o := &Order{}
	o.SetCreatedAt(time.Now())
	for _, i := range items {
		o.Add(i)
	}
	return o
}

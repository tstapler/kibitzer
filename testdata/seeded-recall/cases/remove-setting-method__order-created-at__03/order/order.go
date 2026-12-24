package order

import "time"

type Order struct {
	createdAt time.Time
	items     []string
}

func (o *Order) SetCreatedAt(t time.Time) { o.createdAt = t }
func (o *Order) CreatedAt() time.Time     { return o.createdAt }
func (o *Order) Add(s string)             { o.items = append(o.items, s) }

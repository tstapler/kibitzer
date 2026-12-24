package orders

import "fmt"

type Order struct {
	ID     string
	Status string
}

func Cancel(o *Order) error {
	if o.Status == "shipped" {
		return fmt.Errorf("cannot cancel shipped order %s", o.ID)
	}
	o.Status = "cancelled"
	return nil
}

func Ship(o *Order) error {
	if o.Status != "paid" {
		return fmt.Errorf("order %s not paid", o.ID)
	}
	o.Status = "shipped"
	return nil
}

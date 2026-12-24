package orders

import "fmt"

type Order struct {
	Number string
	Total  int
}

type Repo interface {
	GetAllOrders() ([]Order, error)
	OrderByNumber(n string) (Order, error)
}

func Lookup(r Repo, number string) (Order, error) {
	all, err := r.GetAllOrders()
	if err != nil {
		return Order{}, err
	}
	for i := range all {
		if all[i].Number == number {
			return all[i], nil
		}
	}
	return Order{}, fmt.Errorf("order %s not found", number)
}

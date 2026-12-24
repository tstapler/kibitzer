package orders

type Order struct {
	Number string
	Total  int
}

type Repo interface {
	GetAllOrders() ([]Order, error)
	OrderByNumber(n string) (Order, error)
}

func Lookup(r Repo, number string) (Order, error) {
	return r.OrderByNumber(number)
}

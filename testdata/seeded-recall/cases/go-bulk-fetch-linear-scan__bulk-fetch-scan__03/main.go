package catalog

import "errors"

type Product struct {
	SKU   string
	Price int
}

type Catalog struct {
	FindAllProducts func() ([]Product, error)
	FindBySKU       func(string) (Product, error)
}

func (c *Catalog) PriceOf(sku string) (int, error) {
	products, err := c.FindAllProducts()
	if err != nil {
		return 0, err
	}
	var found *Product
	for i := range products {
		if products[i].SKU == sku {
			found = &products[i]
			break
		}
	}
	if found == nil {
		return 0, errors.New("unknown sku")
	}
	return found.Price, nil
}

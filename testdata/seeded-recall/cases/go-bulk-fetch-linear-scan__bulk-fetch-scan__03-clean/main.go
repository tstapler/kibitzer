package catalog

type Product struct {
	SKU   string
	Price int
}

type Catalog struct {
	FindAllProducts func() ([]Product, error)
	FindBySKU       func(string) (Product, error)
}

func (c *Catalog) PriceOf(sku string) (int, error) {
	p, err := c.FindBySKU(sku)
	if err != nil {
		return 0, err
	}
	return p.Price, nil
}

package recipe

type Ingredient struct {
	Name string
	Qty  float64
}

type Recipe struct {
	Yield       int
	Ingredients []Ingredient
}

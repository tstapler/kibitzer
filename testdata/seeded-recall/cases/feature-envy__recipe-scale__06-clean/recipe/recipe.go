package recipe

import "math"

type Ingredient struct {
	Name string
	Qty  float64
}

type Recipe struct {
	Yield       int
	Ingredients []Ingredient
}

func (r *Recipe) Scaled(servings int, round bool) []Ingredient {
	f := float64(servings) / float64(r.Yield)
	out := make([]Ingredient, 0, len(r.Ingredients))
	for _, in := range r.Ingredients {
		q := in.Qty * f
		if round {
			q = math.Round(q)
		}
		out = append(out, Ingredient{Name: in.Name, Qty: q})
	}
	return out
}

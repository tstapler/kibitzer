package plan

import (
	"math"

	"m/recipe"
)

type Planner struct{ round bool }

func (p *Planner) Scaled(r *recipe.Recipe, servings int) []recipe.Ingredient {
	f := float64(servings) / float64(r.Yield)
	out := make([]recipe.Ingredient, 0, len(r.Ingredients))
	for _, in := range r.Ingredients {
		q := in.Qty * f
		if p.round {
			q = math.Round(q)
		}
		out = append(out, recipe.Ingredient{Name: in.Name, Qty: q})
	}
	return out
}

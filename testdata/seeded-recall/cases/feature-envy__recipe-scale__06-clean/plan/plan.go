package plan

import "m/recipe"

type Planner struct{ round bool }

func (p *Planner) Scaled(r *recipe.Recipe, servings int) []recipe.Ingredient {
	return r.Scaled(servings, p.round)
}

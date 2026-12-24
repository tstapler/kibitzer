package stats

var hits int

func Hit()      { hits++ }
func Take() int { n := hits; hits = 0; return n }

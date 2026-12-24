package router

func Load(defs [][2]string) []*Route {
	var out []*Route
	for _, d := range defs {
		out = append(out, &Route{path: d[0], method: d[1]})
	}
	return out
}

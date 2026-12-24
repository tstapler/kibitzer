package router

func Load(defs [][2]string) []*Route {
	var out []*Route
	for _, d := range defs {
		r := &Route{path: d[0]}
		r.SetMethod(d[1])
		out = append(out, r)
	}
	return out
}

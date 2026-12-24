package router

type Route struct {
	path   string
	method string
}

func (r *Route) SetMethod(m string)       { r.method = m }
func (r *Route) Matches(p, m string) bool { return r.path == p && r.method == m }

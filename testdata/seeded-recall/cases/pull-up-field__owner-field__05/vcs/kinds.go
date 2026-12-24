package vcs

type Repo struct {
	Resource
	Owner string
	Stars int
}

type Gist struct {
	Resource
	Owner string
	Files int
}

func (r *Repo) Path() string { return r.Owner + "/" + r.URL }
func (g *Gist) Path() string { return g.Owner + "/" + g.URL }

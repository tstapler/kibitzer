package vcs

type Resource struct {
	URL   string
	Owner string
}

func (r *Resource) Path() string { return r.Owner + "/" + r.URL }

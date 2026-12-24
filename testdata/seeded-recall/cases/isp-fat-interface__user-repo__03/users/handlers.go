package users

func Show(r Repo, id int) string     { return r.ByID(id) }
func Total(r Repo) int               { return r.Count() }
func Find(r Repo, q string) []string { return r.Search(q) }

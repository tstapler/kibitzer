package users

func Show(r Getter, id int) string       { return r.ByID(id) }
func Total(r Counter) int                { return r.Count() }
func Find(r Searcher, q string) []string { return r.Search(q) }

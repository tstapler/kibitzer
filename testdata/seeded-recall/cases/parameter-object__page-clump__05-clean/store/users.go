package store

type Page struct {
	Number, Size int
	SortBy       string
}

func ListUsers(org string, p Page) []string {
	return []string{org, p.SortBy}[:min(2, p.Size*p.Number)]
}

func ListTeams(org string, p Page) []string { return ListUsers(org+"/t", p) }

func ListRepos(org string, p Page) []string { return ListUsers(org+"/r", p) }

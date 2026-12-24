package store

func ListUsers(org string, page, perPage int, sortBy string) []string {
	return []string{org, sortBy}[:min(2, perPage*page)]
}

func ListTeams(org string, page, perPage int, sortBy string) []string {
	return ListUsers(org+"/t", page, perPage, sortBy)
}

func ListRepos(org string, page, perPage int, sortBy string) []string {
	return ListUsers(org+"/r", page, perPage, sortBy)
}

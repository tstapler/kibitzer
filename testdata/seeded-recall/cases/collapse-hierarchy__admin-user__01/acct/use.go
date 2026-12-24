package acct

func Welcome(a *Admin) string { return a.Greeting() + " <" + a.Email + ">" }

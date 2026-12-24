package acct

func Welcome(a *User) string { return a.Greeting() + " <" + a.Email + ">" }

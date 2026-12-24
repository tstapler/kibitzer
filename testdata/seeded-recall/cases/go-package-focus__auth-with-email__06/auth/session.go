package auth

func Revoke(t *Token) { t.Exp = t.Exp.AddDate(-1, 0, 0) }

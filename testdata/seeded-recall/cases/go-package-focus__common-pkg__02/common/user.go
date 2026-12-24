package common

type User struct {
	ID    int
	Email string
}

func (u User) Domain() string {
	for i := range u.Email {
		if u.Email[i] == '@' {
			return u.Email[i+1:]
		}
	}
	return ""
}

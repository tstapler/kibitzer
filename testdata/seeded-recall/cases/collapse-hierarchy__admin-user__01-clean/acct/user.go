package acct

type User struct {
	Name  string
	Email string
}

func (u *User) Greeting() string { return "hi " + u.Name }

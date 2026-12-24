package audit

type Login struct {
	Event
	User string
}

func NewLogin(user, src string) *Login { return &Login{Event: newEvent(src), User: user} }

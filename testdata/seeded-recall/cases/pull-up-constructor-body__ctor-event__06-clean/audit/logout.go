package audit

type Logout struct {
	Event
	User string
}

func NewLogout(user, src string) *Logout { return &Logout{Event: newEvent(src), User: user} }

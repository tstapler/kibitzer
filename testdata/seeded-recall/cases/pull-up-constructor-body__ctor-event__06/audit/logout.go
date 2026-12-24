package audit

import "time"

type Logout struct {
	Event
	User string
}

func NewLogout(user, src string) *Logout {
	l := &Logout{User: user}
	l.At = time.Now()
	l.Source = src
	return l
}

package audit

import "time"

type Login struct {
	Event
	User string
}

func NewLogin(user, src string) *Login {
	l := &Login{User: user}
	l.At = time.Now()
	l.Source = src
	return l
}

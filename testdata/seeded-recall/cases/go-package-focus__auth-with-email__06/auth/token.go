package auth

import "time"

type Token struct {
	Sub string
	Exp time.Time
}

func Issue(sub string) Token { return Token{Sub: sub, Exp: time.Now().Add(time.Hour)} }
func (t Token) Valid() bool  { return time.Now().Before(t.Exp) }

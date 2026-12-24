package dbconn

import "fmt"

type Credentials struct {
	User     string
	Password string
}

type Host string

func Connect(h Host, c Credentials) string {
	return fmt.Sprintf("postgres://%s:%s@%s/app", c.User, c.Password, h)
}

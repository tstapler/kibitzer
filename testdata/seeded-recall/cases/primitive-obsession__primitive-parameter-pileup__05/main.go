package dbconn

import "fmt"

func Connect(host, user, password string) string {
	return fmt.Sprintf("postgres://%s:%s@%s/app", user, password, host)
}

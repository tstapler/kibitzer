package dsn

import "fmt"

func Postgres(host string, port int, user, password, dbname string) string {
	return fmt.Sprintf("postgres://%s:%s@%s:%d/%s", user, password, host, port, dbname)
}

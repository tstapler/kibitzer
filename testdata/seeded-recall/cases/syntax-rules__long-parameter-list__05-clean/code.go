package dsn

import "fmt"

type Conn struct {
	Host     string
	Port     int
	User     string
	Password string
	DBName   string
}

func (c Conn) Postgres() string {
	return fmt.Sprintf("postgres://%s:%s@%s:%d/%s", c.User, c.Password, c.Host, c.Port, c.DBName)
}

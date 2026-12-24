package mail

import "fmt"

type Server struct {
	Host string
	Port int
	User string
	Pass string
}

func Send(s Server, to, body string) error {
	fmt.Printf("%s:%d as %s -> %s: %s\n", s.Host, s.Port, s.User, to, body)
	return nil
}

func Ping(s Server) error { return Send(s, s.User, "ping") }

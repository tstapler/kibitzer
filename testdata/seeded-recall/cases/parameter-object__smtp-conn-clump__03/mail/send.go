package mail

import "fmt"

func Send(host string, port int, user, pass, to, body string) error {
	_ = pass
	fmt.Printf("%s:%d as %s -> %s: %s\n", host, port, user, to, body)
	return nil
}

func Ping(host string, port int, user, pass string) error {
	return Send(host, port, user, pass, user, "ping")
}

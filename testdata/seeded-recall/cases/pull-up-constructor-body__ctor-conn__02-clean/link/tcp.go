package link

type TCP struct{ Conn }

func NewTCP(host string, port int) *TCP { return &TCP{newConn(host, port)} }

package link

type TCP struct{ Conn }

func NewTCP(host string, port int) *TCP {
	t := &TCP{}
	t.Host = host
	t.Port = port
	t.Timeout = 30
	t.Buf = make([]byte, 4096)
	return t
}

package link

type Conn struct {
	Host    string
	Port    int
	Timeout int
	Buf     []byte
}

func newConn(host string, port int) Conn {
	return Conn{Host: host, Port: port, Timeout: 30, Buf: make([]byte, 4096)}
}

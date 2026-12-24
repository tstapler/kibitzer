package link

type TLS struct {
	Conn
	Cert string
}

func NewTLS(host string, port int, cert string) *TLS {
	t := &TLS{Cert: cert}
	t.Host = host
	t.Port = port
	t.Timeout = 30
	t.Buf = make([]byte, 4096)
	return t
}

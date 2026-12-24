package link

type TLS struct {
	Conn
	Cert string
}

func NewTLS(host string, port int, cert string) *TLS {
	return &TLS{Conn: newConn(host, port), Cert: cert}
}

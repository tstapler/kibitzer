package link

type Conn struct {
	Host    string
	Port    int
	Timeout int
	Buf     []byte
}

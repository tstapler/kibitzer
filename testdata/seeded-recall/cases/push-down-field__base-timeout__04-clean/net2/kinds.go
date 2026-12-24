package net2

import "time"

type TCPConn struct {
	Conn
	Deadline time.Time
}
type UDPConn struct{ Conn }
type UnixConn struct{ Conn }

func (t *TCPConn) Expired() bool { return time.Now().After(t.Deadline) }
func (u *UDPConn) Host() string  { return u.Addr }
func (u *UnixConn) Path() string { return u.Addr }

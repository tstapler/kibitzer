package net2

import "time"

type Conn struct {
	Addr     string
	Deadline time.Time
}

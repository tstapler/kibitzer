package a

import "example.com/oracle/b"

func Run() {
	b.Helper()
	local()
}

func local() {}

package storage

type Reader interface {
	Read(k string) []byte
	List(prefix string) []string
	Stat(k string) int
}

type Writer interface {
	Write(k string, v []byte)
	Delete(k string)
	Copy(a, b string)
	Move(a, b string)
}

type Locker interface {
	Lock(k string)
	Unlock(k string)
}

type Snapshotter interface {
	Snapshot() string
	Restore(s string)
}
